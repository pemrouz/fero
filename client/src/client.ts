// The step object (client DESIGN 2.1): the client with no I/O. It reads no clock, sets no timer
// and opens no socket. Its inputs are `up(link)` and `down(link)` from whoever holds the sockets,
// `deliver(link, bytes)`, and `tick(now)`, the world's monotonic milliseconds; its time is its
// last tick's. Its one output is `drain()`: the links to dial, each link's frame for the turn,
// and the links to close. A write or a call asks for a drain once through `wake`, which the
// driver gives (`queueMicrotask` live, the step's end in the world, the scripted server in
// tests). Every copy is put on its link inside `drain()`, and only on a link that is up, so one
// frame a link a turn is made in one place (`write-surface.13`, link.ts) and no copy waits on a
// link for its attempt to end before it.
//
// It joins the parts, and each keeps its own state: the links (link.ts), the opens with their
// hints and routes (opens.ts, route.ts), the lookups of a client with no `hosts` (find.ts), the session and the other streams (stream.ts), the
// attempts not ended (attempts.ts), what waits for a selection to catch up (behind.ts), the
// selections (select.ts) and the lease (lease.ts). A verb's checks at issue are in a file of
// their own (write.ts, batch.ts, room.ts, setfn.ts, call.ts, get.ts, connect.ts), between the
// two that every verb shares: `#to` here, and `Attempts.issue`, which numbers and queues the ask.
// A process has one client and one session, shared by every resource it opens (API 7).
import { rule } from './rule.ts'
import { type Collected, collected, leaseMs, randomBytes } from './world.ts'
import { type Printer, type Sink, printer, stderr } from './fault.ts'
import { Unread } from './unread.ts'
import { EMPTY, END_CODE, STALE_ATTEMPT } from './codec/code.ts'
import { sameBytes } from './codec/num.ts'
import { type Answer, readAnswer } from './codec/answer.ts'
import { ANSWER, DELTA, END, HELLO, LISTING, MESSAGE_HEAD, PING, SNAP, type Message } from './codec/frame.ts'
import { readHello, readPing } from './codec/link.ts'
import { readListing } from './codec/heal.ts'
import { Finder, type Seeds } from './find.ts'
import { SLOTS, slotOfStep } from './codec/slot.ts'
import { type Drained, type Link, LinkFault, Links } from './link.ts'
import { Behind } from './behind.ts'
import { Attempts, type To, type Told } from './attempts.ts'
import { type Holder, type OpenEvent, Opens, type Resource, SESSIONS } from './opens.ts'
import { type Attempt } from './attempt.ts'
import { Stream, Streams } from './stream.ts'
import { Ack, Handle, ended } from './handle.ts'
import { isRoom, keyToRead, noKey } from './key.ts'
import { type Rows, otherRows } from './shape.ts'
import { GIVEN, MARKED, NO_LEASE, type NoTie, READ, type Tally, encodeMark, encodeWrite, hookOf, type Issued, type Item, itemAtIssue, optsOf, touchAtIssue } from './write.ts'
import { type Batched, batchAtIssue } from './batch.ts'
import { roomAtIssue } from './room.ts'
import { callAtIssue } from './call.ts'
import { type Beats, Cluster, type ClusterHost, LOOK_MS, Outcomes, Pulse, type Seen, Writes, looks, made } from './cluster.ts'
import { isFn } from './lens.ts'
import { Guard, type Room } from './memory.ts'
import { TICK_MS, type Net, Timers, soonest } from './net.ts'
import { KEYS } from './opening.ts'
import { Selections } from './select.ts'
import { type Rt, runtime } from './data.ts'
import { type FoldTally } from './fold.ts'
import { Handle as LinkHandle, type LiveLink, linkArgs } from './connect.ts'
import { Lease, type LeaseWrite, SESSION_MS, leaseKey } from './lease.ts'
import { VERSIONED, aborted, getArgs, noRows, roomVersion, waitOf } from './get.ts'
import { runSetFn, setFnAtIssue } from './setfn.ts'
import { Silence, type Waits } from './silence.ts'
import { FeroError, refused, removed } from './error.ts'

/** What makes a client. */
export interface ClientOptions {
  /** The client's project: its HELLO names it, and the server's must too. */
  project: string
  /** Asks the driver for one drain. Called once until the drain. */
  wake: () => void
  /** Where a link's fault goes: the fault printer unless given. */
  fault?: (link: number, e: unknown) => void
  /** The client's time at the start, in the world's monotonic milliseconds: `clock`'s, or 0, unless given. */
  now?: number
  /**
   * The driver's clock, in the same milliseconds. What starts a wait or a deadline between two ticks
   * starts it at this time: a server's ticks can be seconds apart. With none, its last tick's.
   */
  clock?: () => number
  /** Where a throw from app code's callback goes: the fault printer unless given (2.1). */
  print?: Printer
  /** Where a line of fero's own goes, `connect.wait`'s and `link-ends.6`'s: stderr unless given. */
  say?: Sink
  /** Whether the app is in development: a lost link gives a line then (`link-ends.6`). Off unless true. */
  development?: boolean
  /** The times by which a link that says nothing is asked, and left (silence.ts): the live client's. With none, no link is. */
  silence?: Waits
  /** What this process uses, and the `memory` key in bytes, or null with none: what bounds the wholes it holds (memory.ts). With none, nothing does. */
  memory?: { readonly room: Room, readonly most: number | null }
  /**
   * The line (the server page's 2.10): a server life's client for its own asks. Its one link is
   * the line's, local link 0; and a copy goes again with no wait, since Node answers each own ask
   * and its answer comes in a turn.
   */
  line?: boolean
  /**
   * Whether the session holds a lease in `#sessions` (2.7): on unless false. On the
   * line, off unless true: a server life's client asks for one (the server page's 2.12); a client
   * of its own for a call's replay does not.
   */
  lease?: boolean
  /**
   * On the line, how long a copy refused `retry` or `no-leader` waits before it goes again, in
   * ms; 0 unless given, so it goes again at once (spec/SHELL.md 2.8: the live shell's is 50).
   * `resend()` ends every such wait of a write or a call at once.
   */
  lineWait?: number
}

/**
 * Internal, not part of the API: the client, the step object. App code reaches it only through
 * `open`; the world's runner, the socket driver and tests drive it.
 */
export class Client {
  readonly project: string
  /** The `memory` key it was made with, in bytes, or null. */
  readonly memory: number | null
  /** Frames sealed and items encoded, for the counted pins. */
  readonly tally: Tally = { encodes: 0, frames: 0 }
  /** `lane()` calls and commit objects made, for the counted pins (2.1, 5.5). */
  readonly folds: FoldTally = { lanes: 0, runs: 0, commits: 0, delivered: 0, made: 0, heldTrips: 0, parts: 0, versions: 0 }
  /** The client's one `data` Runtime (2.9). */
  readonly rt: Rt = runtime()
  /** Its selections, over every resource it reads (select.ts). */
  readonly reads: Selections
  /** Its failures that wait to be read (`error-shape.2`). */
  readonly unread: Unread
  /** A write's resend span, drawn once per client from the world's bytes, 1,000 to 2,000 ms. */
  readonly span: number
  readonly #wake: () => void
  readonly #fault: (link: number, e: unknown) => void
  #woken = false
  /** The client's time: its last tick's, or a later one its driver's clock gave since. */
  #now: number
  /** The time at this moment, which the client's time moves to. */
  readonly #clock: () => number
  readonly #timers = new Timers()
  readonly #links: Links
  /** What it does of a server that says nothing; null where none can be (2.4). */
  readonly #silence: Silence | null
  /** The lookups of each resource opened with no `hosts` (find.ts). */
  readonly #finder: Finder
  /** An open with no `hosts` was made: from then on the finder's lookups are walked. */
  #finds = false
  /** At a stream's new life its old life's open attempts end `unknown` (2.4): their numbers went with it. */
  readonly #streams = new Streams(() => { this.#attempts.drop((a) => a.life !== a.stream.life, 'unknown', 'its stream began a new life') })
  readonly #opens: Opens
  readonly #attempts: Attempts
  /** The writes' answers and `set(fn)`s that wait for a selection here. */
  readonly #behind: Behind
  /** What an app sees of it: the servers and its open links, and its writes (cluster.ts). */
  readonly #pulse = new Pulse()
  readonly #outcomes = new Outcomes()
  /** What bounds the wholes it holds; null where nothing says what the process uses. */
  readonly #guard: Guard | null
  /** Who listens to either: each holds the process, as a link does. */
  #listening = 0
  /** `set(fn)`s not ended: each holds the process, as a write does. */
  #setFns = 0
  /** What its parts are given (net.ts). */
  readonly #net: Net
  /** In development, the open handles that nothing but app code ends (`link-ends.6`). */
  readonly #lost: Collected<LiveLink> | null
  /** The session's lease (2.7); null on the line unless its maker asked for one. */
  readonly #lease: Lease | null
  /** The lease's writes issued, its register and renews: attempts no app made, for the world's CL2. */
  #leaseWrites = 0
  /** Each resource it had has ended, and none was opened since. */
  #ended = false
  /** The resources a server said are being removed, which end at the next drain. */
  #dropped: Resource[] = []
  /** The session whose register went last: a register names a session never registered before. */
  #leaseSession: bigint | null = null

  constructor(opts: ClientOptions) {
    this.project = opts.project
    this.memory = opts.memory?.most ?? null
    this.#wake = opts.wake
    const print = opts.print ?? printer()
    // By its address: a server that is dialed again and again gives its line once.
    this.#fault = opts.fault ?? ((id, e) => {
      const link = this.#links.get(id)
      print(link === undefined ? 'a read' : `the link to ${link.address}`, e)
    })
    const { clock: driver } = opts
    this.#now = opts.now ?? driver?.() ?? 0
    this.#links = new Links(opts.project, opts.line === true)
    this.#silence = opts.silence === undefined ? null : new Silence(opts.silence)
    this.#finder = new Finder(this.#links)
    const b = randomBytes(2)
    this.span = 1000 + (((b[0] as number) | ((b[1] as number) << 8)) % 1001)
    const clock = (): number => this.#now
    const session = (): bigint => this.session.id
    const lineWait = opts.lineWait ?? 0
    if (!(lineWait >= 0)) throw new RangeError('fero: a line wait of no length')
    this.#clock = driver === undefined ? clock : () => {
      const t = driver()
      if (t > this.#now) this.#now = t
      return this.#now
    }
    const { memory } = opts
    const after = (ms: number, fire: () => void): () => void => this.#timers.add(this.#clock() + ms, fire)
    this.#guard = memory === undefined ? null : new Guard(memory.room, memory.most, { after, spare: () => this.reads.spare(), changed: () => { this.#pulse.beat() }, less: 'End links on whole resources, link only the rows you need' })
    const net: Net = {
      get now() { return clock() },
      clock: this.#clock,
      get session() { return session() },
      span: this.span,
      lineWait,
      rt: this.rt,
      tally: this.folds,
      linkTo: (address) => this.#links.to(address),
      isUp: (address) => this.#links.isUp(address),
      hint: (res, link) => { this.#opens.check(res, link) },
      poke: () => { this.#poke() },
      fault: (link, e) => { this.#fault(link, e) },
      print,
      say: opts.say ?? stderr,
      moved: (res) => { this.#behind.moved(res) },
      lined: (reader) => this.#attempts.lined(reader),
      whenShort: () => this.#attempts.whenShort(),
      pulse: this.#pulse,
      outcomes: this.#outcomes,
      lapsed: (s) => { if (s === this.session && this.#lease !== null) this.#lapse() },
      dropped: (res) => {
        this.#dropped.push(res)
        this.#poke()
      },
      guard: this.#guard,
      after,
    }
    this.#net = net
    this.unread = new Unread(this.#clock, net.say)
    const gone = new Set<string>()
    this.#lost = opts.development === true ? collected((l) => { l.lost(net.say, gone) }) : null
    this.reads = new Selections(net)
    this.#behind = new Behind(this.reads)
    this.#opens = new Opens(net, this.#links, this.reads, this.#finder, (res, fresh) => {
      this.reads.learned(res, fresh)
      this.#attempts.learned(res, fresh)
    }, (res, why, over) => {
      this.reads.closed(res, why, over)
      // A stream's leader judges the writes asked before its log was known: it takes a whole row.
      if (over) this.#attempts.drop((a) => a.resource === res.name, why.code, 'the open\'s check')
      else if (why.code !== 'no-rows') this.#attempts.drop((a) => a.resource === res.name, why.code, 'asked as plain rows, before its log was known', why.hint)
    }, () => { this.#over() })
    this.#attempts = new Attempts(net, this.#links, this.#opens, this.#streams, this.reads, this.#behind, this.tally)
    const lease = opts.line === true ? opts.lease === true : opts.lease !== false
    this.#lease = lease ? new Lease(this.sessionMs()) : null
  }

  /**
   * `session.ms`: a lease lapses this long after its last renew's writer time, and the client
   * renews every third of it (2.7). 10,000 ms (API 9), the span a server ends a lease at.
   * No option names it (V5-61; 2.7): the world's clients and the tests' take a shorter
   * span from a subclass that overrides this, as a seed that runs 2 s of world time needs, and
   * an app's test world gives its own.
   */
  protected sessionMs(): number { return leaseMs(SESSION_MS) }

  /** The process's session: its stream (2.4). An attempt keeps the stream it was made on. */
  get session(): Stream { return this.#streams.session }

  /** The client's time, the latest it was told. */
  get now(): number { return this.#now }

  /** How many subscription numbers its links keep, so a late frame is known (for the tests). */
  get numbered(): number {
    let n = 0
    for (const link of this.#links.all()) n += link.subs.size
    return n
  }

  /** The attempts not ended, in the order made. */
  get open(): readonly Attempt[] { return this.#attempts.open }

  /** Whether the queue's line is short (spec/SURFACE.md 5.19 pick 12): what a `changes()` reader waits for. */
  get short(): boolean { return this.#attempts.short() }

  /** Resolves once the queue's line is short. */
  whenShort(): Promise<void> { return this.#attempts.whenShort() }

  // ---- The open (2.2) ----

  /**
   * Opens `name` on its `hosts`, or, with none, through `rendezvous` (find.ts), or gives it if it
   * is open already. At the client's first open, `#sessions`' hint goes beside its own, to the
   * same seed, or found as it is found (2.2 step 2).
   */
  resource(name: string, hosts: readonly string[], rendezvous: readonly string[] = [], keys = KEYS, rows: Rows | null = null): Resource {
    const had = this.#opens.get(name)
    if (had !== undefined) return had
    this.#ended = false
    const res = this.#opens.add(name, hosts, rendezvous, keys, rows)
    if (hosts.length === 0) this.#finds = true
    if (this.#opens.get(SESSIONS) === undefined) {
      this.#opens.add(SESSIONS, hosts, rendezvous, KEYS, true)
      // The lease's register, beside `#sessions`' hint (2.7).
      if (this.#lease !== null) this.#leaseRegister()
    }
    this.#poke()
    return res
  }

  /**
   * An open of `res` that says how its rows are kept, or nothing, and may hold them all: refused
   * where another open, or its log, says another word (`resource-shape.1`), and a hold of a
   * stream's rows, which keeps none.
   */
  says(res: Resource, rows: Rows | null, all: boolean): FeroError | null {
    if (rows !== null) {
      res.rows ??= rows
      if (res.rows !== rows) return otherRows(res.name, rows, res.rows, res.learned ? 'its log' : 'this client')
      res.said = true
    }
    return all ? this.#noRows(res, 'hold: \'all\'') : null
  }

  /** The refusal of `what`, a read of `res`, where it is known to be a stream (`stream-rows.2`). Off, it goes out. */
  #noRows(res: Resource, what: string): FeroError | null {
    return res.rows === false && rule('stream-rows.2', () => true, false) ? noRows(res.name, what) : null
  }

  /** `fn` is told as the open's hints are answered, or `connect.wait` has passed: at once, if its open has resolved. */
  listen(res: Resource, fn: (e: OpenEvent) => void): void { this.#opens.listen(res, fn) }

  // ---- What app code issues (2.3, 2.6, 2.9) ----

  /** The resource an issue names and the handle it came from, or `closed`. */
  #to(at: Resource | Holder, what: string): To | FeroError {
    const to: To = 'res' in at ? { res: at.res, holder: at } : { res: at, holder: null }
    if (to.res.closed || to.holder?.closed === true) return to.res.failed ?? refused('closed', to.res.name, { detail: `${what} on a closed handle` })
    return to
  }

  /**
   * A set, a remove, an assignment or an op. Gives its handle; a FeroError when a check at issue
   * refuses it, so a verb's handle rejects and an assignment throws; or, for a deriver's `from`,
   * what the deriver's hook gives. `given` is a caller's stream and its number; with none the
   * client takes the number on its session.
   */
  write(at: Resource | Holder, steps: readonly unknown[], type: 'update' | 'remove', value: unknown, opts: unknown,
    given?: { stream: Stream, number: bigint }, told?: Told): Handle<unknown> | FeroError {
    const to = this.#to(at, 'a write')
    if (to instanceof FeroError) return to
    const name = to.res.name
    // An app's set(fn). A caller's stream, the lease's write and the line take none: itemAtIssue refuses it.
    if (type === 'update' && isFn(value) && given === undefined && told === undefined && this.#links.line === null) {
      return this.#setFn(to, steps, value, opts)
    }
    const o = optsOf(name, opts, steps.length > to.res.depth)
    if (o instanceof FeroError) return o
    const hook = hookOf(o.from)
    if (o.from !== undefined && hook === null) {
      return refused('bad-arg', name, { detail: 'a from that is not a running deriver\'s', hint: 'Leave from out: only a running deriver\'s write carries it.' })
    }
    const item = itemAtIssue(to.res, steps, type, value, o, this.#noTie(hook !== null || given?.stream.mark === true, given !== undefined))
    if (item instanceof FeroError) return item
    if (hook === null) return this.#issueWrite(to, item, given?.stream ?? this.session, given?.number, told)
    // Only a deriver's e carries a hook, so the write it takes is marked, and encoded once here
    // (2.15): `writeGiven` sends it later.
    const body = encodeWrite(name, item, true, this.tally)
    return body instanceof FeroError ? body : hook({ ...item, resource: name, body, reader: (o.from as { [READ]?: unknown })[READ] })
  }

  /**
   * Why a write here may tie no row (spec/SURFACE.md 5.17 pick 1), null where it may: a marked
   * write, one on a stream its caller gave, and any on a client with no lease.
   */
  #noTie(marked: boolean, given: boolean): NoTie | null {
    return marked ? MARKED : given ? GIVEN : this.#lease === null ? NO_LEASE : null
  }

  /** A write with its checks made goes on `stream`, marked on a deriver's: its one encode, then its issue. */
  #issueWrite(to: To, item: Item, stream: Stream, given?: bigint, told?: Told): Handle<Ack> | FeroError {
    const marked = stream.mark
    const body = encodeWrite(to.res.name, item, marked, this.tally)
    if (body instanceof FeroError) return body
    return this.#attempts.issue(to, { kind: 'write', stream, given, marked, key: item.key, told, body, timeout: item.timeout }) as Handle<Ack>
  }

  /**
   * A write its caller has checked (`itemAtIssue`), on the caller's stream, which the client
   * numbers: a handler's, whose run reads the row's group first (the server page's 2.9).
   */
  writeChecked(at: Resource | Holder, item: Item, stream: Stream): Handle<Ack> | FeroError {
    const to = this.#to(at, 'a write')
    return to instanceof FeroError ? to : this.#issueWrite(to, item, stream)
  }

  /**
   * `set(fn)` (2.27; setfn.ts): its handle, and its first read. Each try reads as `get({ version:
   * true })` does, calls `fn` and writes through `write`, guarded by what it read, so a write of
   * it is checked and counted as a set's.
   */
  #setFn({ res, holder }: To, steps: readonly unknown[], fn: (now: unknown) => unknown, opts: unknown): Handle<unknown> | FeroError {
    const name = res.name
    const key = this.#noRows(res, 'set(fn)') ?? setFnAtIssue(res, steps, opts)
    if (key instanceof FeroError) return key
    const { rows, path, text, timeout } = key
    const until = this.#clock() + (timeout ?? 0)
    // A full queue refuses it here, before its first read, with nothing sent and `fn` not called:
    // its first write's bytes are not known yet, so they count as none. Each of its writes is
    // checked again as it is issued.
    const full = this.#attempts.full(res, text, 0)
    if (full !== null) return full
    const row = rows[0] as string
    const handle = new Handle<unknown>(name)
    this.#setFns++
    runSetFn(name, text, path.length > 0, fn, {
      read: () => {
        if (res.closed || holder?.closed === true) return Promise.reject(refused('closed', name, { key: text, detail: 'set(fn) on a closed handle' }))
        return this.reads.get(res, rows, path, VERSIONED)
      },
      wait: (current, go, stop) => this.#behind.add({ res: name, slot: slotOfStep(row), row, at: current, go, fn: { holder, stop } }),
      write: (value, cond, told) => {
        const w = this.write(holder ?? res, [...rows, ...path], 'update', value, { if: cond, timeout: timeout && Math.max(1, until - this.#clock()) }, undefined, told)
        return w instanceof FeroError ? w : null
      },
      after: (ms, fire) => this.#net.after(ms, fire),
      over: () => { this.#setFns-- },
      print: (where, e) => { this.#net.print(where, e) },
    }, handle, timeout)
    return handle
  }

  /**
   * A write the deriver's hook took, issued later on a deriver's stream with its number (2.15).
   * Its checks were made at the hook, where `fn` wrote, and its bytes, marked, were encoded there
   * once: they go as they are, so a write that waited behind a join sends what `fn` handed in
   * then, not what its value holds now (`write-surface.2`).
   */
  writeGiven(at: Resource | Holder, w: Issued, given: { stream: Stream, number: bigint }): Handle<Ack> | FeroError {
    const to = this.#to(at, 'a write')
    if (to instanceof FeroError) return to
    const name = to.res.name
    if (w.resource !== name) throw new RangeError(`fero: a write to ${w.resource} issued on ${name}`)
    if (!given.stream.mark) throw new RangeError('fero: a write the hook took goes on a deriver\'s stream, bit 63 set')
    if (w.body.kind !== 'item' || !w.body.marked) throw new RangeError('fero: a write the hook took, encoded marked')
    return this.#attempts.issue(to, { kind: 'write', stream: given.stream, given: given.number, marked: true, key: w.key, body: w.body, reader: w.reader, timeout: w.timeout }) as Handle<Ack>
  }

  /** `touch({ ttl, if })` on a row's lens, or `f.touch([k], opts)` (2.29): the row's end anew, its value kept. Answered as a set is. */
  touch(at: Resource | Holder, steps: readonly unknown[], opts: unknown): Handle<Ack> | FeroError {
    const to = this.#to(at, 'a touch')
    if (to instanceof FeroError) return to
    const item = touchAtIssue(to.res, steps, opts)
    return item instanceof FeroError ? item : this.#issueWrite(to, item, this.session)
  }

  /**
   * A batch (2.25; batch.ts): two items or more are one attempt of one number, answered `Ack[]`
   * in the items' order. A list of no item answers `[]` and sends nothing; a list of one goes as
   * that one write, answered `[ack]`.
   */
  batch(at: Resource | Holder, writes: unknown, opts: unknown): Handle<Ack[]> | FeroError {
    const to = this.#to(at, 'a batch')
    if (to instanceof FeroError) return to
    const b = batchAtIssue(to.res, writes, opts, this.tally, this.#noTie(false, false))
    return b instanceof FeroError ? b : this.#issueBatch(to, b, this.session)
  }

  /** A batch its caller has checked, and so encoded and counted (`batchAtIssue`), on the caller's stream, as `writeChecked` is a write. */
  batchChecked(at: Resource | Holder, b: Batched, stream: Stream): Handle<Ack[]> | FeroError {
    const to = this.#to(at, 'a batch')
    return to instanceof FeroError ? to : this.#issueBatch(to, b, stream)
  }

  /** A batch with its checks made goes on `stream`: the one encode of a list of one, then its issue. */
  #issueBatch(to: To, b: Batched, stream: Stream): Handle<Ack[]> | FeroError {
    // A batch takes no mark (`srchi-marks.15`), and a deriver's stream marks every write it carries.
    if (stream.mark) throw new RangeError('fero: a batch goes on a stream with no mark')
    const name = to.res.name
    const [first] = b.items
    if (first === undefined) return ended<Ack[]>(name, true, [])
    const body = b.body ?? encodeWrite(name, first, false, this.tally)
    if (body instanceof FeroError) return body
    return this.#attempts.issue(to, { kind: 'write', stream, marked: false, key: first.key, items: b.items.map((i) => i.key.text), body, timeout: b.timeout }) as Handle<Ack[]>
  }

  /**
   * A room write (2.26; room.ts): `room.set(rows, opts)`, `type` update, or `room.remove(opts)`,
   * remove, on the room `steps`, its one step; answered one `Ack` of key `[room]`. `stream` is the
   * session's but for a server's run stream, as a call's is.
   */
  room(at: Resource | Holder, steps: readonly unknown[], type: 'update' | 'remove', rows: unknown, opts: unknown, stream: Stream = this.session): Handle<Ack> | FeroError {
    const to = this.#to(at, 'a write')
    if (to instanceof FeroError) return to
    // A room write takes no mark (`srchi-marks.15`), and a deriver's stream marks every write it carries.
    if (stream.mark) throw new RangeError('fero: a room write goes on a stream with no mark')
    const r = roomAtIssue(to.res.name, steps, type, rows, opts, this.tally)
    if (r instanceof FeroError) return r
    return this.#attempts.issue(to, { kind: 'write', stream, marked: false, ...r }) as Handle<Ack>
  }

  /** A deriver's bare mark (SHAPES 7.5 field 14) of its output slot `slot`, on its stream. */
  mark(at: Resource | Holder, stream: Stream, slot: number, number: bigint): Handle<Ack> | FeroError {
    const to = this.#to(at, 'a mark')
    if (to instanceof FeroError) return to
    if (!stream.mark) throw new RangeError('fero: a bare mark goes on a deriver\'s stream, bit 63 set')
    if (!(Number.isInteger(slot) && slot >= 0 && slot < SLOTS)) throw new RangeError(`fero: an output slot below 4,096, not ${slot}`)
    const body = encodeMark(to.res.name, slot, this.tally)
    if (body instanceof FeroError) return body
    return this.#attempts.issue(to, { kind: 'mark', stream, given: number, marked: true, key: noKey(), slot, body }) as Handle<Ack>
  }

  /**
   * A method call (2.6; call.ts), numbered in the session's stream, or not at all on the root.
   * `stream` is the session's but for a server's run stream (the server page's 2.9).
   */
  call(at: Resource | Holder, steps: readonly unknown[], method: unknown, arg: unknown, opts: unknown, stream: Stream = this.session): Handle<unknown> | FeroError {
    const to = this.#to(at, 'a call')
    if (to instanceof FeroError) return to
    const c = callAtIssue(to.res, steps, method, arg, opts, this.tally)
    return c instanceof FeroError ? c : this.#attempts.issue(to, { kind: 'call', stream, marked: false, ...c })
  }

  /**
   * `connect()` on the root or at `steps` (2.9): its handle. Its arguments and its key are checked
   * at issue, and a refusal throws there.
   */
  connect(at: Resource | Holder, steps: readonly unknown[], args: readonly unknown[]): unknown {
    const to = this.#to(at, 'connect()')
    if (to instanceof FeroError) throw to
    const { res } = to
    const opts = linkArgs(res.name, args)
    if (opts instanceof FeroError) throw opts
    const none = this.#noRows(res, 'connect()')
    if (none !== null) throw none
    const key = keyToRead(res, steps)
    if (key instanceof FeroError) throw key
    const link = this.reads.connect(res, key.rows, key.path, opts.fn, opts)
    const h = new LinkHandle(link)
    if (this.#lost !== null && opts.signal === null && opts.until === null) link.watch(h, this.#lost)
    return h
  }

  /**
   * `changes(opts)` on the root or at `steps` (logs.ts; spec/LOG.md pick 9): its reader, opened at
   * the call. Its arguments and its key are checked at issue, and a refusal throws there.
   */
  changes(at: Resource | Holder, steps: readonly unknown[], args: readonly unknown[]): unknown {
    const to = this.#to(at, 'changes()')
    if (to instanceof FeroError) throw to
    const key = keyToRead(to.res, steps)
    if (key instanceof FeroError) throw key
    return this.reads.logs.open(to.res, key.rows, key.path, args[0])
  }

  /** `past(pos, opts)` at `steps` (past.ts; spec/PAST.md): a promise of what was there. */
  past(at: Resource | Holder, steps: readonly unknown[], args: readonly unknown[]): Promise<unknown> {
    const to = this.#to(at, 'past()')
    if (to instanceof FeroError) return Promise.reject(to)
    const none = this.#noRows(to.res, 'past()')
    if (none !== null) return Promise.reject(none)
    const key = keyToRead(to.res, steps)
    return key instanceof FeroError ? Promise.reject(key) : this.reads.logs.past(to.res, key.rows, key.path, args[0], args[1])
  }

  /** `get()` on the root or at `steps` (2.9): a promise of the value. */
  get(at: Resource | Holder, steps: readonly unknown[], args: readonly unknown[]): Promise<unknown> {
    const to = this.#to(at, 'get()')
    if (to instanceof FeroError) return Promise.reject(to)
    const { res } = to
    const opts = getArgs(res.name, args, steps.length === 0)
    if (opts instanceof FeroError) return Promise.reject(opts)
    const none = this.#noRows(res, 'get()')
    if (none !== null) return Promise.reject(none)
    const key = keyToRead(res, steps)
    if (key instanceof FeroError) return Promise.reject(key)
    if (opts.version && isRoom(res, steps)) return Promise.reject(roomVersion(res.name))
    // A signal that has aborted ends the read before anything is sent (spec/READS.md pick 7).
    if (opts.signal?.aborted === true) return Promise.reject(aborted(res.name, [...key.rows, ...key.path], waitOf(opts.when !== null), null))
    return this.reads.get(res, key.rows, key.path, opts)
  }

  /**
   * A caller-supplied stream (2.4): its caller names its id and gives its numbers. With `given`
   * false the client numbers it as a session's (a server's run stream: the server page's 2.9).
   */
  stream(id: bigint, given = true): Stream { return this.#streams.add(new Stream(id, given)) }

  /** The caller of `s` makes no more asks on it: its id is let go once the last of them has ended. */
  streamOver(s: Stream): void { this.#streams.over(s) }

  /** Another server took `resource`: what a handler's run asked of it here ends `unknown`, `refused` if it never left. */
  runsOver(resource: string): void {
    this.#attempts.drop((a) => a.resource === resource && a.stream.onWrote !== null, 'unknown', 'another server took the call\'s table')
  }

  // ---- A table's removal (spec/DROP.md) ----

  /**
   * `fero.drop(name)`: resolves once the table is gone, or where each of `hosts` has none of that
   * name; rejects `timeout` after `timeout` ms. What has the table open here ends, as anywhere else.
   * `named` is called once a server said which table it is.
   */
  drop(name: string, hosts: readonly string[], rendezvous: readonly string[], timeout: number, named = (): void => {}): Promise<void> {
    const h = this.hold(this.resource(name, hosts, rendezvous))
    return new Promise((ok, no) => {
      this.#opens.drop(h.res, timeout, named, (why, id) => {
        if (why === null) {
          this.#removed(h.res)
          // The name may have been opened anew meanwhile.
          const now = this.#opens.get(name)
          if (now !== undefined && id !== null && sameBytes(now.id, id)) this.#removed(now)
        }
        this.release(h)
        if (why === null) ok()
        else no(why)
      })
    })
  }

  /** The server this client runs in says that the table of `name` is gone (server/main.ts). */
  removed(name: string): void {
    const res = this.#opens.get(name)
    if (res !== undefined) this.#removed(res)
  }

  /** The table of `res` was removed: all of it ends here, as at its last handle's close(). */
  #removed(res: Resource): void {
    if (res.closed) return
    this.#opens.gone(res.id)
    res.failed = removed(res.name)
    this.#attempts.removed(res.name)
    this.#behind.stop(res.name, null, 'fero.drop()')
    this.close(res, res.failed)
  }

  // ---- The lease (2.7) ----

  /**
   * The lease starts again: its register, of a session never registered before, so a session
   * this client registered once is never written alive again after it may have lapsed: a close
   * and a new first open, or a register that got no `done`, take a new one.
   */
  #leaseRegister(): void {
    const old = this.#leaseSession === this.session.id ? this.#streams.renew() : null
    this.#leaseSession = this.session.id
    this.#leaseWrite((this.#lease as Lease).start())
    // A tied write of the old one that never left goes under the new one, and waits for its
    // register (spec/SURFACE.md 5.17 pick 2).
    if (old !== null) this.#attempts.moved(old, this.session)
    this.#pulse.beat()
  }

  /**
   * Writes the lease row of the session now in `#sessions`: the register, a plain write, or a
   * renew, guarded by the version of the last `done` (2.7). One is out at a time, and it ends
   * before the lease writes again: a lapse comes at its own end, and a close ends it.
   */
  #leaseWrite(w: LeaseWrite): void {
    const lease = this.#lease as Lease
    const sessions = this.#opens.get(SESSIONS)
    if (sessions === undefined) return lease.failed(this.#now)
    const session = this.session, made = this.#now
    const told: Told = (ok, value) => {
      // The session moved on while this one was out: it is news of the old one's lease.
      if (session !== this.session) return
      if (ok) {
        lease.done((value as Ack).version, made, this.#now)
        // The register's done: the session's tied writes go (spec/SURFACE.md 5.17 pick 2).
        if (w.count === 0) this.#attempts.leased(session)
        return
      }
      // A renew of the session now answered `conflict`: its lapse has committed. After any
      // other end the lease goes on.
      if (w.count > 0 && value instanceof FeroError && value.code === 'conflict') this.#lapse()
      else lease.failed(this.#now, value instanceof FeroError && value.code === 'timeout')
    }
    const opts = w.version === null ? undefined : { if: { version: w.version } }
    const h = this.write(sessions, [leaseKey(this.session.id)], 'update', w.count, opts, undefined, told)
    if (h instanceof FeroError) lease.failed(this.#now)
    else this.#leaseWrites++
  }

  /** How many stream ids the client holds apart, past sessions not yet let go among them (2.7). */
  get streamIds(): number { return this.#streams.size }

  /** The lease's writes issued so far (2.7): each an attempt, encoded once as any. */
  get leaseWrites(): number { return this.#leaseWrites }

  /**
   * The session lapsed (2.7), as a renew's `conflict` or an attempt's `lapsed` says: a new
   * session at once, which every later attempt takes, and its register. The old stream keeps its
   * id and numbers while an attempt of it is open: each goes on to its group's own answer, `done`
   * or `lapsed` (V5-54).
   */
  #lapse(): void {
    const old = this.session
    // Off, each open attempt of the old session ends `unknown`, as before V5-54.
    if (!rule('client-sessions.5', () => true, false)) this.#attempts.drop((a) => a.stream === old, 'unknown', 'its session lapsed')
    this.#leaseRegister()
  }

  // ---- Handles and close (`open.6`'s half) ----

  /**
   * A new handle of `res`, as an open gives one, with its `hold` until its close(): `'all'`, every
   * row, a whole selection (`open.3`); a size in bytes, the rows closed selections leave (`share.3`).
   */
  hold(res: Resource, hold: 'all' | number = 0): Holder {
    res.handles++
    const all = hold === 'all' ? this.reads.connect(res, [], [], null) : null
    if (all !== null) all.opening = true
    const h: Holder = { res, closed: false, all, size: hold === 'all' ? 0 : hold }
    if (hold !== 0) res.holds.add(h)
    return h
  }

  /** What `h`'s app sees of the servers, its open links and its writes. */
  cluster(h: Holder): Cluster {
    const seen: Seen = { name: h.res.name, closed: () => h.closed, listening: (by) => { this.#listening += by }, print: this.#net.print }
    const host: ClusterHost = {
      session: () => this.session.id,
      peers: () => this.#links.peers(),
      opened: (res) => this.reads.opened(res),
      health: () => this.#guard?.health() ?? [],
    }
    const pulse = this.#pulse
    const beats: Beats = {
      get beats() { return pulse.beats },
      listen: (fn) => {
        const unhear = pulse.listen(fn), stop = looks((ms, fire) => this.#net.after(ms, fire), () => { this.#asks(h.res) })
        return () => { unhear(); stop() }
      },
    }
    return new Cluster(seen, beats, () => made(host, h.res), this.writes(seen))
  }

  /** Asks a server of `res` it is connected to who leads, and who its members are, unless it asked within the second. */
  #asks(res: Resource): void {
    const at = this.#now - res.asked < LOOK_MS || res.routes === null ? null : this.#links.anyOf(res.name, res.routes.all())
    if (at === null) return
    res.asked = this.#now
    this.#opens.check(res, this.#links.to(at))
  }

  /** What `seen`'s app sees of this process's writes. */
  writes(seen: Seen): Writes { return new Writes(seen, this.#outcomes, () => this.open) }

  /**
   * Answers the writes and calls in flight of handle `h` `closed` (2.2, "The handle"): outcome
   * `unknown` once a copy left, `refused` before; each number is a hole. At the resource's last
   * handle, every attempt of the resource still in flight, any handle's or none's. `last`: a
   * server says so itself, since it also counts what holds the name and has made no write.
   */
  answerClosed(h: Holder, last = h.res.handles <= 1): void {
    // An open refused after it went on (`open.4`) has nothing in flight, and its name may be another's now.
    if (h.closed || h.res.closed) return
    this.#gone(h.res.name, last ? null : h, 'close()')
  }

  /** What is in flight of handle `h`, or, with none, of the whole of `res`, is told `closed`: `what` ended it. */
  #gone(res: string, h: Holder | null, what: string): void {
    this.#attempts.drop((a) => h === null ? a.resource === res : a.holder === h, 'closed', `${what} while it was in flight`)
    this.#behind.stop(res, h, what)
  }

  /**
   * Closes handle `h` alone: a later write on it is refused `closed` at issue. The resource
   * ends at its last handle (`open.6`), `last` as `answerClosed` has it; before it, the whole its
   * open held is let go as a link's is. Gives whether `h` was open.
   */
  release(h: Holder, last = h.res.handles <= 1): boolean {
    if (h.closed) return false
    h.closed = true
    h.res.handles--
    // Who listened through it is told, and ends.
    this.#pulse.beat()
    this.#outcomes.pulse.beat()
    const held = h.res.holds.delete(h)
    if (last) this.close(h.res)
    else if (held) {
      h.all?.end('close')
      this.reads.fit(h.res)
    }
    return true
  }

  /**
   * Ends a resource: a later write on it is refused `closed` at issue. A link is shared
   * (`links.1`), so the links close only when the last resource ends; then `#sessions` is
   * forgotten too, and the next open starts again as the first did (2.2, "The handle"). Gives whether
   * it was open. `why`: what its links and reads end with, where no app closed it.
   */
  close(res: Resource, why: FeroError | null = null): boolean {
    if (res.closed) return false
    this.reads.closed(res, why)
    this.#opens.end(res)
    this.#attempts.ended(res.name)
    this.#outcomes.closed(res.name)
    return true
  }

  /**
   * The client's end (`stopClient`, live.ts; a server's stop): each resource ends as at the
   * `close()` of its last handle, since no answer comes any more and no tick ends a wait
   * (`error-shape.3`).
   */
  end(what = 'close()'): void {
    for (const res of this.#opens.apps()) {
      this.#gone(res.name, null, what)
      this.close(res)
    }
    this.#opens.stop(what)
  }

  /**
   * No resource is left, the last closed or its open refused. The lease stops with `#sessions`
   * (2.7); the next first open starts it again, for a new session. A lease write still out ends
   * `closed`, as an app's does at its resource's last handle, since its links go now.
   *
   * The session ends with it, so its tied rows go at once: one copy goes of a remove of its lease
   * row, where its link is up, and nothing waits for the answer (2.7, "A clean end").
   */
  #over(): void {
    this.#ended = true
    const sessions = this.#opens.get(SESSIONS)
    if (this.#lease?.stop() === true && sessions !== undefined) {
      this.write(sessions, [leaseKey(this.session.id)], 'remove', undefined, undefined)
      this.#attempts.send()
    }
    this.#attempts.drop((a) => a.resource === SESSIONS, 'closed', 'close() while it was in flight')
    this.#links.closeAll()
    this.#poke()
  }

  // ---- The driver's inputs ----

  /** A link the driver dialed is up: what waits on it, and its HELLO, go at the next drain. */
  up(id: number): void {
    const link = this.#links.get(id)
    if (link === undefined || link.state !== 'dialing') return
    link.state = 'up'
    this.#pulse.beat()
    link.heard = this.#now
    // A directory link's lookups go at the next drain.
    if (!link.directory) this.#opens.up(link)
    this.#attempts.up(link)
    this.#poke()
  }

  /** A link is down: each ask on it is lost, and goes again by 2.4's last row. */
  down(id: number): void {
    const link = this.#links.get(id)
    if (link === undefined) return
    this.#lose(link)
  }

  /**
   * A frame from the server on link `id`. The bytes of its `flow` messages are freed once its
   * fold has returned, sinks included (spec/SURFACE.md 5.19 pick 6), so a slow sink paces its link;
   * a drain from a sink sends what was freed before it.
   */
  deliver(id: number, bytes: Uint8Array): void {
    const link = this.#links.get(id)
    if (link === undefined || link.state === 'closed') return
    let freed = 0
    link.sign(this.#clock())
    try {
      for (const m of link.read(bytes)) {
        const took = this.#message(link, m)
        freed += took
        this.#guard?.took(took)
      }
    } catch (e) {
      this.#fault(link.id, e)
      this.#links.close(link)
      this.#lose(link)
      this.#poke()
      return
    }
    // Off, nothing is freed: the server sends no more past the window.
    if (freed > 0 && rule('subscribe.17', () => true, false)) {
      link.freed += freed
      this.#poke()
    }
  }

  /** Bytes came on link `id` that end no frame yet: its server lives. */
  heard(id: number): void { this.#links.get(id)?.sign(this.#clock()) }

  /** The silent links at a tick (silence.ts): one asked for a sign of life, or lost and closed. */
  #listen(silence: Silence): void {
    for (const link of this.#links.all()) {
      const did = silence.tick(link, this.#now)
      if (did === null) continue
      if (did === 'lost') {
        this.#links.close(link)
        this.#lose(link)
      }
      this.#poke()
    }
  }

  /**
   * Whether app code waits on this client: an open neither resolved nor refused, a write or a
   * call not ended, or a failure of one not said yet, a write's `done` held for a selection, a
   * `get()` with no answer, or a `connect()` link not ended. The lease's own writes in `#sessions` are no wait. A live shell
   * holds its process while it is true (spec/SHELL.md 2.12). It changes nothing.
   */
  waits(): boolean {
    if (this.#opens.waiting() || this.#attempts.waiting()) return true
    return this.#behind.any || this.#setFns > 0 || this.#listening > 0 || this.unread.waits || this.reads.waiting() || this.reads.watching()
  }

  /** Whether no resource is left of those it had: a live process's client ends then (live.ts). False before the first. */
  get over(): boolean { return this.#ended }

  /**
   * When the client next needs a tick, or null: its lease's next renew, a wait's end, a deadline, an
   * ask that goes again, a `CREDIT` that waits for its frees to stop. All `tick()` acts on: a shell
   * that ticks the client only on a wake ticks it then too (the server page's 2.12), and so does an
   * app's test world, where a wait left out here would never end (spec/WORLD.md 2).
   */
  due(): number | null {
    return soonest(
      this.#lease?.due ?? null, this.#opens.next(), this.#attempts.next(), this.reads.next(), this.#timers.next(), this.unread.due(),
      this.#finds ? this.#finder.next() : null, this.#links.owes() ? this.#now + TICK_MS : null, this.#silence?.next(this.#links.all(), this.#now) ?? null,
    )
  }

  /** Whether a lookup through the directory is due or out (find.ts). */
  finding(): boolean { return this.#finds && this.#finder.finding() }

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
    this.#timers.tick(this.#now)
    this.unread.tick(this.#now)
    if (this.#silence !== null) this.#listen(this.#silence)
    if (this.#links.tick() || this.#due()) this.#poke()
  }

  /** Whether a hint, an attempt or a subscription is due to go. */
  #due(): boolean {
    return (this.#finds && this.#finder.due(this.#now)) || this.#opens.due() || this.#attempts.due() || this.reads.due()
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
   * puts a `CREDIT` of what it freed, once it is owed, and seals its messages into its frame.
   */
  drain(): Drained {
    this.#woken = false
    for (const res of this.#dropped.splice(0)) this.#removed(res)
    this.reads.send()
    if (this.#finds) this.#finder.send(this.#now)
    this.#opens.send()
    this.#attempts.send()
    this.#streams.letGo((s) => this.#attempts.rides(s))
    const out = this.#links.drain()
    this.tally.frames += out.frames.length
    return out
  }

  // ---- Reading ----

  /** One message of a frame read on `link`; gives the bytes it frees, a message of `flow`'s alone. */
  #message(link: Link, m: Message): number {
    if (link.directory) {
      this.#directory(link, m)
      return 0
    }
    switch (m.verb) {
      case HELLO: {
        if (link === this.#links.line) throw new LinkFault('a HELLO on the line')
        if (link.peer !== null) throw new LinkFault('a second HELLO')
        const h = readHello(m.body)
        if (h.project !== this.project) throw new LinkFault(`its server is in the project ${h.project}, not ${this.project}`)
        if (h.role !== 'member') throw new LinkFault(`a HELLO of a ${h.role}`)
        link.peer = h
        this.#silence?.hello(link, this.#now)
        this.#opens.reached(link)
        return 0
      }
      case ANSWER:
        if (link.peer === null && link !== this.#links.line) throw new LinkFault('an ANSWER before the server\'s HELLO')
        this.#answer(link, readAnswer(m.flags, m.body))
        return 0
      case SNAP: case DELTA: case END:
        if (link.peer === null) throw new LinkFault('a message of the live link before the server\'s HELLO')
        // Each of `flow`'s messages counts from its verb to its end, as the server counts it. A
        // late one of a subscription that left the server is freed as it is dropped, so it leaves
        // no credit there (`subscribe.19`). Off, it is never freed.
        return this.reads.message(link, m) || rule('subscribe.19', () => true, false) ? MESSAGE_HEAD + m.body.length : 0
      case PING:
        if (link.peer === null) throw new LinkFault('a PING before the server\'s HELLO')
        readPing(m.flags, m.body)
        return 0
      default:
        throw new LinkFault(`a message of verb ${m.verb}, which this client does not read`)
    }
  }

  /**
   * A message on a directory link (spec/HEAL.md 2.13): the directory's `HELLO`, of role 3 and no
   * project, then `LISTING`s. A listing that names an address lets its resource's hints go.
   */
  #directory(link: Link, m: Message): void {
    if (m.verb === HELLO) {
      if (link.peer !== null) throw new LinkFault('a second HELLO')
      const h = readHello(m.body)
      if (h.role !== 'directory' || h.project !== '') throw new LinkFault(`a directory link's HELLO of a ${h.role} of the project ${h.project}`)
      link.peer = h
      this.#silence?.hello(link, this.#now)
      return
    }
    if (m.verb !== LISTING) throw new LinkFault(`a message of verb ${m.verb} on a directory link`)
    if (link.peer === null) throw new LinkFault('a LISTING before the directory\'s HELLO')
    const s = this.#finder.listing(link, readListing(m.body), this.#now)
    if ((s === null || !this.#found(s, null)) && this.#due()) this.#poke()
  }

  /**
   * `s` has seeds to ask, as `Opens.found` says: its resource's hints may go to them, unless they are
   * a listing's and a check was answered since. Gives whether they may.
   */
  #found(s: Seeds, lost: string | null): boolean {
    const res = this.#opens.get(s.name)
    if (res === undefined || res.seeds !== s || s.pick(0) === null || (lost === null && s.at !== null)) return false
    this.#opens.found(res, lost)
    return true
  }

  /** One answer, by 2.4's table. Only the latest copy's counts (`client-sessions.1`). */
  #answer(link: Link, ans: Answer): void {
    const sent = link.asks.get(ans.ask)
    if (sent === undefined) throw new LinkFault(`an answer to ask ${ans.ask}, not out on this link`)
    // An answer an ask cannot get closes the link (2.4, "What each answer does").
    if (ans.code === END_CODE || ans.code === STALE_ATTEMPT || ans.code === EMPTY) throw new LinkFault(`an answer of code ${ans.code} to an ask`)
    // A group with no member could take no ask: a layout that names one is a fault, never learned.
    const empty = ans.check?.groups.find((g) => g.members.length === 0)
    if (empty !== undefined) throw new LinkFault(`a check's answer whose group ${empty.number} has no member`)
    if (sent.attempt === null) this.#opens.answer(link, sent.hint, ans)
    else this.#attempts.answer(link, sent, ans)
  }

  /**
   * A link is lost: its hints, its copies and its subscriptions go elsewhere, and the member there
   * has failed (`soft-directory.9`). A directory link's lookups go again later.
   */
  #lose(link: Link): void {
    this.#links.drop(link)
    this.#pulse.beat()
    if (link.directory) {
      this.#finder.lost(link, this.#now)
      return
    }
    const again = this.#finder.failed(link.address, this.#now)
    this.#opens.lost(link)
    for (const s of again) {
      if (s.finds) this.#opens.around(s)
      if (s.beside) this.#found(s, link.address)
    }
    this.#attempts.lost(link)
    link.asks.clear()
    this.reads.lost(link)
    if (this.#due()) this.#poke()
  }
}

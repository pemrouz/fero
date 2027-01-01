// The attempts under way (client DESIGN 2.4): each write, bare mark and call of this client not
// ended, in the order made. An attempt is encoded at issue, then sent as copies, each with a
// fresh head; its answer is read by 2.4's table, the rows of it that are a stream's in attempt.ts
// and the routing's in route.ts. A copy is put on its link inside the client's drain, and only on
// a link that is up, so none waits on a link for its attempt to end before it.
import { rule } from './rule.ts'
import { type AskBody, type AskHead } from './codec/ask.ts'
import { type Answer } from './codec/answer.ts'
import { type SlotAt } from './codec/cursor.ts'
import { DONE, DROPPED, FENCED, GAP, LAPSED, MOVED, NO_LEADER, RETRY, UNKNOWN, WRONG_CLUSTER } from './codec/code.ts'
import { VERSION } from './codec/frame.ts'
import { sameBytes } from './codec/num.ts'
import { slotOfStep } from './codec/slot.ts'
import { acksOf } from './batch.ts'
import { type Behind } from './behind.ts'
import { asksAnew, callTarget, callWords, newNumber, pastDeadline, unknownIsFinal } from './call.ts'
import { FeroError, NEVER_LEFT, refused, removed } from './error.ts'
import { Ack, Handle } from './handle.ts'
import { type Key } from './key.ts'
import { type Link, LinkFault, type Links, type SentCopy } from './link.ts'
import { type Holder, type Opens, type Resource, SESSIONS } from './opens.ts'
import { Queue } from './queue.ts'
import { NOT_NOW_MS, notNow } from './route.ts'
import { AGAIN_MS, type Net } from './net.ts'
import { type Selections } from './select.ts'
import { type Attempt, type Grant, before, gapAgain, isLatest, leftOut, neverLogged, numbersOf } from './attempt.ts'
import { type Stream, type Streams } from './stream.ts'
import { type Tally, ackOf, bodyOf, refusalOf } from './write.ts'

/** A write never sent within this long fails `timeout`, outcome `refused` (2.4). */
export const WRITE_MS = 10_000
/**
 * The writes a client keeps out to a group until a server hands it a grant (spec/SURFACE.md
 * 5.19 pick 7): half the queue, so a write can wait where its deadline still ends it unsent.
 */
export const GRANT_FIRST = 256
/**
 * After `gap`, the writes go again this long after: at the client's next tick, never in the
 * turn the answer came, so a server that answers `gap` at once meets one copy a tick.
 */
export const GAP_MS = 1

/** Told when an attempt ends, after its handle: the lease's way to hear its own writes (2.7). */
export type Told = (ok: boolean, value: unknown) => void

/** The resource an ask names, and the handle that issued it, if one did. */
export interface To { readonly res: Resource, readonly holder: Holder | null }

/** What a verb asks to go, its checks made. */
export interface Ask {
  readonly kind: Attempt['kind']
  readonly stream: Stream
  /** The caller's number, else the stream's next. */
  readonly given?: bigint | undefined
  /** Whether it is a deriver's marked write, or a bare mark. */
  readonly marked: boolean
  /** Its key, a batch's first item's. A root call names no row. */
  readonly key: Key
  /** A bare mark's output slot; any other ask's slot is its key's. */
  readonly slot?: number
  readonly method?: string | undefined
  readonly items?: Attempt['items']
  /** What it asks, encoded once by the verb (`write-surface.2`). */
  readonly body: AskBody
  /** How long its caller waits: a call always says, and a write with none has `WRITE_MS` to leave. */
  readonly timeout?: number | undefined
  /** Whether a call is asked anew once lost. */
  readonly retry?: boolean
  /** Called with the answer, after the handle. */
  readonly told?: Told | undefined
  /** A deriver's write whose `from` is a log entry: that entry's reader (`srchi-marks.13`). */
  readonly reader?: unknown
}

/** Whether an attempt's body ties its row, or a batch's ties one of its rows, to its session (spec/SURFACE.md 5.17). */
const tiedBody = (body: AskBody): boolean => body.kind === 'item' && body.tied === true

/** No steps: a write's head carries none, since its key rides its body. */
const NONE: readonly never[] = []

/** What names an ask made in `stream`: its next number in `resource`'s `slot` (none on the root), and its next call id. */
const under = (stream: Stream, resource: string, slot: number | null): Pick<Attempt, 'stream' | 'number' | 'call' | 'life' | 'name'> => {
  const call = ++stream.calls
  return { stream, number: slot === null ? 0n : stream.take(resource, slot), call, life: stream.life, name: { stream: stream.id, call } }
}

/** The key an attempt's FeroError names: a batch's the one of its write refused, `item`, if the answer names one (spec/SURFACE.md 5.8 pick 12). */
const keyOf = (a: Attempt, item = -1): readonly string[] | undefined => (a.items === undefined ? a.key : a.items[item])

/**
 * Where `a`, answered done, wrote (spec/METHODS.md pick 20); null where its answer does not say: a
 * call that wrote more than it names, and a repeat whose answer is no longer kept.
 */
const wroteOf = (a: Attempt, { places, version, skipped }: Answer): readonly SlotAt[] | null => {
  if (a.kind === 'call') return places?.length === 0 ? null : places ?? []
  return version !== null && a.slot !== null ? [{ slot: a.slot, at: version }] : skipped ? null : []
}

/**
 * The FeroError `a` ends with at an answer's refusal: a call's says where its method is called, or
 * whether what it wrote stays.
 */
const refusal = (a: Attempt, ans: Answer, outcome: 'refused' | 'unknown'): Error =>
  refusalOf(ans, { ...(a.body.kind === 'call' ? callWords(ans.code, ans.reason, a.key.length > 0 && outcome === 'refused') : {}), outcome, resource: a.resource, key: keyOf(a, ans.item), attempt: a.name, retryAfter: ans.retryAfter ?? undefined }, a.body)

/** The attempts not ended. */
export class Attempts {
  readonly #net: Net
  readonly #links: Links
  readonly #opens: Opens
  readonly #reads: Selections
  readonly #behind: Behind
  readonly #streams: Streams
  readonly #tally: Tally
  /** The app's writes among them: each holds its bytes in `queued` until its end. */
  readonly #queue = new Queue()
  #open: Attempt[] = []
  /** The copies waiting out a not-now wait. */
  readonly #notNow = new Set<Attempt>()
  /** The sessions whose lease's register is `done` (2.7): a tied write of any other waits (spec/SURFACE.md 5.17 pick 2). */
  readonly #leased = new WeakSet<Stream>()
  /** How many attempts wait in `lease`: while none does, an untied issue looks no further. */
  #held = 0
  /** Each group's grant, by its resource and number (spec/SURFACE.md 5.19 picks 7 and 8): a resource's go at its end. */
  readonly #grants = new Map<string, Map<number, Grant>>()
  /** How many attempts wait in `grant`: while none does, a send that holds no place looks no further. */
  #granting = 0
  /**
   * The queue's line: marked writes past its limit, and bare marks behind one of their stream, in
   * the order made (5.19 pick 12). A caller's number rides in each as its `number`; one drawn is 0
   * until it leaves.
   */
  readonly #line: Attempt[] = []
  /** Told once the line is short. */
  #short: (() => void)[] = []

  constructor(net: Net, links: Links, opens: Opens, streams: Streams, reads: Selections, behind: Behind, tally: Tally) {
    this.#net = net
    this.#links = links
    this.#opens = opens
    this.#streams = streams
    this.#reads = reads
    this.#behind = behind
    this.#tally = tally
  }

  /** The attempts not ended, in the order made. */
  get open(): readonly Attempt[] { return this.#open.filter((a) => a.state !== 'done') }

  /** Whether app code waits on one: the lease's own writes in `#sessions` are no wait. */
  waiting(): boolean { return this.#open.some((a) => a.state !== 'done' && a.resource !== SESSIONS) }

  /** Whether one of them rides stream `s`. */
  rides(s: Stream): boolean { return this.#open.some((a) => a.state !== 'done' && a.stream === s) }

  /** Whether an app's write to `res` waits in the queue (`write-surface.12`): not on the line, and not fero's own. */
  #counts(res: Resource): boolean { return this.#links.line === null && res.name !== SESSIONS }

  /** Why an app's write of `bytes` to `key` finds no room in the queue, or null. */
  full(res: Resource, key: readonly string[] | undefined, bytes: number): FeroError | null {
    return this.#counts(res) ? this.#queue.full(res.name, key, bytes, this.#lined()) : null
  }

  /** Whether the line holds a write, which no write may pass (5.19 pick 12). */
  #lined(): boolean { return this.#line.length > 0 }

  /** Whether the line is short: it holds no write, so the reader a marked write came from may go on (5.19 pick 12). */
  short(): boolean { return this.#line.length === 0 }

  /** Resolves once the line is short. */
  whenShort(): Promise<void> { return this.short() ? Promise.resolve() : new Promise((go) => { this.#short.push(go) }) }

  /** Whether the line holds a write whose `from` is an entry of `reader`: that reader waits for the line (spec/LOG.md pick 13). */
  lined(reader: unknown): boolean { return this.#line.some((a) => a.reader === reader) }

  /**
   * An ask whose checks are made goes: the queue's limit, for an app's or a marked write; its
   * number, none on a root call; and its attempt. Gives its handle. A marked write past the limit
   * waits in line, and so does a bare mark behind one of its stream: its number is checked but
   * not kept, and it is not sent, until it leaves the line (5.19 pick 12).
   */
  issue({ res, holder }: To, ask: Ask): Handle<unknown> | FeroError {
    const { kind, stream, given, told, key, items, body } = ask
    const queued = kind === 'write' && this.#counts(res) ? body.bytes.length : -1
    const full = queued < 0 ? null : this.#queue.full(res.name, items === undefined ? key.text : undefined, queued, this.#lined())
    // A marked write is never refused `backpressure` (`srchi-marks.13`). Off, it is, so no line forms.
    const lined = (full !== null && rule('srchi-marks.13', () => ask.marked, false)) || (kind === 'mark' && this.#line.some((l) => l.stream === stream))
    if (full !== null && !lined) return full
    // Another client's stream keeps its ids apart from that client's alone, and its new life
    // would end none of this client's attempts: refused here, before any state changes.
    if (!this.#streams.has(stream)) throw new RangeError('fero: a stream this client did not make; take one from its stream()')
    const first = key.rows[0]
    const slot = ask.slot ?? (first === undefined ? null : slotOfStep(first))
    // A call id is a JavaScript number, so a life's ids end below 2^53: refused here, never in a drain.
    if (stream.calls >= 2 ** 53 - 1) throw new RangeError('fero: a stream\'s call ids end below 2^53 in one life; a caller\'s stream takes a new life')
    let number = 0n
    if (slot !== null) {
      if (given === undefined) number = lined ? 0n : stream.take(res.name, slot)
      else {
        stream.give(res.name, slot, given, !lined)
        number = given
      }
    }
    const now = this.#net.clock()
    const handle = new Handle<unknown>(res.name)
    const call = ++stream.calls
    const a: Attempt = {
      kind, stream, slot, number, call, life: stream.life, marked: ask.marked, body,
      rows: kind === 'call' ? key.rows : NONE, path: kind === 'call' ? key.path : NONE, key: key.text, items,
      name: { stream: stream.id, call },
      resource: res.name, holder, until: now + (ask.timeout ?? WRITE_MS), timed: ask.timeout !== undefined, retry: ask.retry === true, queued: -1, place: null, copies: 0, state: 'line', at: now, wait: null, left: false, clear: false, unsure: false, refused: null, last: null, turn: 0, where: null,
      // A log reader not open yet holds the writes made after its call to its selection (`changes.1`). Off, none waits.
      held: rule('changes.1', () => this.#reads.logs.holdOf(res.name, slot), null), reader: ask.reader, method: ask.method, told: null,
      // Once: a write past its `timeout` still has its answer to come.
      end: (ok, value) => {
        if (handle.settled) return
        handle.end(ok, value)
        told?.(ok, value)
      },
    }
    this.#open.push(a)
    this.#net.outcomes.pulse.beat()
    if (lined) this.#line.push(a)
    else this.#goes(a, queued)
    this.#net.poke()
    return handle
  }

  /** `a` takes its place in the queue, of `queued` bytes (-1: none), and goes, or waits for its session's register. */
  #goes(a: Attempt, queued: number): void {
    const waits = this.#waitsLease(a.stream, a.resource, a.slot, tiedBody(a.body))
    if (waits) this.#held++
    a.state = waits ? 'lease' : 'new'
    a.queued = queued
    if (queued >= 0) this.#queue.add(queued)
  }

  /**
   * A place in the queue freed, or the line's head ended: the line goes first, in order, each
   * marked write while it finds room, and a bare mark at the head with no room of its own. Once
   * the line is short, what waits on it is told.
   */
  #fromLine(): void {
    for (let a = this.#line[0]; a !== undefined; a = this.#line[0]) {
      const bytes = a.kind === 'write' ? a.body.bytes.length : -1
      if (bytes >= 0 && this.#queue.over(bytes)) return
      this.#line.shift()
      if (a.slot !== null) {
        if (a.number === 0n) a.number = a.stream.take(a.resource, a.slot)
        else a.stream.keep(a.resource, a.slot, a.number)
      }
      this.#goes(a, bytes)
      this.#net.poke()
    }
    if (this.#short.length === 0) return
    const told = this.#short
    this.#short = []
    for (const go of told) go()
  }

  // ---- The lease's wait (spec/SURFACE.md 5.17 pick 2) ----

  /**
   * Whether an attempt made now waits for its session's register: a tied write of a session whose
   * register is not `done` yet, as a write waits for its link; and any attempt of a stream, a
   * resource and a slot where one waits already, so the stream's numbers still go in the order
   * made and none meets `gap` behind one that waits.
   */
  #waitsLease(stream: Stream, resource: string, slot: number | null, tied: boolean): boolean {
    if (!tied && this.#held === 0) return false
    // Off, a tied write goes at once, and its leader refuses it `retry` until its server has
    // applied the register (`presence-rows.5`, the kernel's half).
    return rule('presence-rows.5', () => (tied && !this.#leased.has(stream))
      || this.#open.some((b) => b.state === 'lease' && b.stream === stream && b.resource === resource && b.slot === slot), false)
  }

  /** `stream`'s register is `done` (2.7): what waits on it goes at the next drain, in the order made. */
  leased(stream: Stream): void {
    this.#leased.add(stream)
    this.#release(stream)
  }

  /**
   * Each attempt of `stream` that waits for its register goes at the next drain. With none, no
   * drain is asked for, so a client that ties nothing steps as it did before ties.
   */
  #release(stream: Stream): void {
    if (this.#held === 0) return
    let any = false
    for (const a of this.#open) {
      if (a.state !== 'lease' || a.stream !== stream) continue
      a.state = 'new'
      this.#held--
      any = true
    }
    if (any) this.#net.poke()
  }

  /**
   * `a` ended while it waited for its register: what waited behind it alone, up to the next tied
   * write of its slot, goes at the next drain (spec/SURFACE.md 5.17 pick 2).
   */
  #unheld(a: Attempt): void {
    this.#held--
    for (const b of this.#open) {
      if (b.state !== 'lease' || b.stream !== a.stream || b.resource !== a.resource || b.slot !== a.slot) continue
      if (tiedBody(b.body)) return
      b.state = 'new'
      this.#held--
      this.#net.poke()
    }
  }

  /**
   * The session moved on from `old` to `fresh` (2.7: a lapse, or a register that got no `done`).
   * Each tied write of `old` with no copy put on a link yet goes under `fresh` instead, with its
   * next number and call id, and waits for its register: under `old` it would only meet `lapsed`,
   * or wait for a register that never comes. So does every attempt of `old` with no copy out made
   * after it in its resource and slot, in the order made, since each waits behind it (spec/SURFACE.md
   * 5.17 pick 2): under `old` it would land before the tied write, as a remove the tied set then
   * undoes. Each moved number in `old` is a hole, since no server has it; an attempt made before
   * the first moved one goes as it is. An attempt with a copy out goes on under `old`, to its own
   * answer (`client-sessions.5`): a copy is put and leaves in one drain, and a session moves on
   * only between drains.
   */
  moved(old: Stream, fresh: Stream): void {
    // Per resource, the slots where a tied write moved: from it on, each attempt there moves.
    const from = new Map<string, Set<number>>()
    for (const a of this.#open) {
      if (a.state === 'done' || a.state === 'line' || a.stream !== old || a.copies > 0 || a.slot === null) continue
      let slots = from.get(a.resource)
      if (!tiedBody(a.body) && slots?.has(a.slot) !== true) continue
      if (slots === undefined) from.set(a.resource, slots = new Set())
      slots.add(a.slot)
      if (a.life === old.life) old.settle(a.resource, a.slot, a.number, true)
      if (a.state === 'grant') this.#unwait(a)
      if (a.state !== 'lease') this.#held++
      Object.assign(a, under(fresh, a.resource, a.slot))
      a.wait = null
      a.state = this.#leased.has(fresh) ? 'new' : 'lease'
      if (a.state === 'new') this.#held--
    }
    this.#release(old)
  }

  // ---- Sending ----

  /** Whether an attempt is due to go. One whose resource has no layout yet waits for it: `learned()` asks for its drain. */
  due(): boolean { return this.#open.some((a) => this.#isDue(a) && (this.#opens.get(a.resource)?.routes ?? null) !== null) }

  #isDue(a: Attempt): boolean {
    return a.state === 'new' ? a.held?.() !== true : this.#goesAgain(a) && a.at <= this.#net.now
  }

  /** Whether a copy goes at `at`: its wait's end; or, for a write's out with no answer, the resend span's, once it left. */
  #goesAgain(a: Attempt): boolean { return a.state === 'again' || (a.state === 'out' && a.kind !== 'call' && a.left) }

  /** Puts a copy of each attempt that is due on its link. */
  send(): void {
    for (const a of this.#open) if (this.#isDue(a)) this.#send(a)
    this.#open = this.#open.filter((a) => a.state !== 'done')
  }

  /**
   * Puts one copy of `a` on the link its routing names, with a fresh head; or, while that link
   * dials, leaves `a` waiting on it, with no copy put.
   */
  #send(a: Attempt): void {
    this.#notNow.delete(a)
    const { now, span } = this.#net
    const res = this.#opens.get(a.resource)
    const routes = res?.routes ?? null
    if (res === undefined || routes === null) return
    const group = a.slot === null ? null : routes.groupOf(a.slot)
    // Any server of the resource: the one its last answer sent it to, one whose link is up, else its seeds, by turn, else its first member.
    const any = (): string => a.where ?? this.#links.anyOf(res.name, routes.all()) ?? res.seeds.pick(a.turn) ?? routes.target(0)
    const address = a.kind === 'call'
      ? callTarget(group !== null, () => routes.target(group as number), any)
      : routes.target(group as number)
    const link = this.#links.to(address)
    if (link.state !== 'up') {
      a.state = 'wait'
      a.wait = link.id
      return
    }
    // Its first copy takes its place under the grant, or it waits for one.
    if (a.copies === 0 && group !== null && this.#paces(a, group)) return
    // A copy before this one may have been taken unless its answer said it was not.
    if (a.copies > 0 && !a.clear) a.unsure = true
    a.clear = false
    const copy = a.copies++
    const check = !link.checked.has(res.name)
    const head: Omit<AskHead, 'ask'> = {
      kind: a.kind === 'call' ? 'call' : 'write',
      resource: res.id,
      check: check ? { name: res.name, version: VERSION, incarnation: res.incarnation } : null,
      // Worked out again for each copy: a number can become a hole between two.
      numbers: numbersOf(a),
      copy,
      // The call id, taken at issue: the same on every copy (SHAPES 7.5 field 19).
      callId: a.call,
      timeLeft: a.kind === 'call' ? Math.max(0, Math.floor(a.until - now)) : span,
      stage: 0,
      rows: a.rows.slice(),
      path: a.path.slice(),
    }
    link.ask(head, bodyOf(a, this.#tally), { attempt: a, copy, left: false, hint: null, check, table: res.id })
    if (check) link.check(res.name)
    a.state = 'out'
    a.at = now + span
  }

  // ---- The grant (spec/SURFACE.md 5.19 picks 7 and 8) ----

  /** Whether `a` counts against its group's grant: an app's or a marked write, not the lease's, off the line. */
  #paced(a: Attempt): boolean { return a.kind === 'write' && a.resource !== SESSIONS && this.#links.line === null }

  /** The grant of `resource`'s `group`: `GRANT_FIRST` until a server hands one. */
  #grantOf(resource: string, group: number): Grant {
    let groups = this.#grants.get(resource)
    if (groups === undefined) this.#grants.set(resource, groups = new Map())
    let g = groups.get(group)
    if (g === undefined) groups.set(group, g = { most: GRANT_FIRST, out: 0, waiting: [] })
    return g
  }

  /**
   * `resource` ended at its last handle: its grants go with it, so an open of it again starts at
   * `GRANT_FIRST`, but while a write of it is out or waits for its grant (`open.6` off), which
   * keeps them all.
   */
  ended(resource: string): void {
    const groups = this.#grants.get(resource)
    if (groups !== undefined && [...groups.values()].every((g) => g.out === 0 && g.waiting.length === 0)) this.#grants.delete(resource)
  }

  /**
   * Whether `a`, its first copy about to go, waits in `grant` (`admission-credits.1`): a write
   * whose group has its grant's writes out, each held from its first copy to its end; or any
   * attempt behind one that waits in its stream, resource and slot, so none meets `gap`. Else a
   * write takes a place. Off, every write goes.
   */
  #paces(a: Attempt, group: number): boolean {
    const paced = this.#paced(a)
    if ((!paced && this.#granting === 0) || a.place !== null) return false
    const g = this.#grantOf(a.resource, group)
    if (rule('admission-credits.1', () => (paced && g.out >= g.most) || g.waiting.some((b) => before(b, a)), false)) {
      a.state = 'grant'
      a.place = g
      g.waiting.push(a)
      this.#granting++
      return true
    }
    if (paced) {
      g.out++
      a.place = g
    }
    return false
  }

  /** `a` waits in `grant` no more: out of its group's waiting list, holding no place. */
  #unwait(a: Attempt): void {
    const waiting = (a.place as Grant).waiting
    waiting.splice(waiting.indexOf(a), 1)
    a.place = null
    this.#granting--
  }

  /**
   * A place under `g` freed, or its grant changed: what waits for it goes, oldest first, each
   * write while a place is free, taking it as it leaves the wait, and an attempt behind one with it.
   */
  #freed(g: Grant): void {
    for (let b = g.waiting[0]; b !== undefined; b = g.waiting[0]) {
      const paced = this.#paced(b)
      if (paced && g.out >= g.most) return
      g.waiting.shift()
      this.#granting--
      b.state = 'new'
      if (paced) g.out++
      else b.place = null
      this.#net.poke()
    }
  }

  // ---- What moves them ----

  /**
   * The time moved: a call past its deadline ends, and so does a write that no copy of left in 10
   * s, or in its `timeout`, one waiting in line or for its grant too, which is then never sent
   * (`admission-credits.2`; off, no write ends so). Of a write past its `timeout` once a copy left,
   * the handle alone ends: the attempt is asked on, since the writes behind it in its stream wait on
   * how it ended (spec/SURFACE.md 5.10 pick 12).
   */
  tick(): void {
    const { now } = this.#net
    for (const a of this.#open) {
      if (a.state === 'done' || now < a.until) continue
      if (a.kind === 'call') this.#end(a, false, pastDeadline(a), true)
      else if (a.left) {
        if (!a.timed) continue
        a.timed = false
        a.told = pastDeadline(a)
        this.#net.outcomes.pulse.beat()
        a.end(false, a.told)
      } else if (rule('admission-credits.2', () => true, false)) {
        this.#end(a, false, refused('timeout', a.resource, { key: keyOf(a), attempt: a.name, hint: NEVER_LEFT, detail: `never sent within ${a.timed ? 'its timeout' : '10 s'}` }), true)
      }
    }
  }

  /** A link is up: what waits on it goes at the next drain. */
  up(link: Link): void {
    for (const a of this.#open) {
      if (a.state !== 'wait' || a.wait !== link.id) continue
      a.state = 'again'
      a.at = this.#net.now
      a.wait = null
    }
  }

  /** When an attempt next needs a tick, or null: a copy goes again, or a deadline that `tick()` acts on passes. */
  next(): number | null {
    let at = Infinity
    for (const a of this.#open) {
      if (a.at < at && this.#goesAgain(a)) at = a.at
      if (a.until < at && a.state !== 'done' && (a.kind === 'call' || !a.left || a.timed)) at = a.until
    }
    return at === Infinity ? null : at
  }

  /** Every copy waiting out a not-now wait that `which` names goes at once. */
  resend(which: (a: Attempt) => boolean = () => true): void {
    let any = false
    for (const a of this.#notNow) {
      if (!which(a)) continue
      this.#notNow.delete(a)
      a.at = this.#net.now
      any = true
    }
    if (any) this.#net.poke()
  }

  /**
   * `res`'s routes were read from a check's answer or a `moved`, and `fresh` are its groups with a
   * new leader, or another only member: a copy that waits out a not-now wait, or an only member's
   * lost dial, for one of them goes at once (2.4, "The wait after not now"). On the line the sign of
   * a leader change is a kind 3 item, which calls `resend`.
   */
  learned(res: Resource, fresh: readonly number[]): void {
    this.#streams.table(res.name, res.id)
    // An attempt made before its resource's routes waits for them, new: the lease's register, made
    // beside `#sessions`' hint. It goes at the next drain.
    if (this.#open.some((a) => a.resource === res.name && a.state === 'new')) this.#net.poke()
    const routes = res.routes
    if (this.#links.line !== null || routes === null || fresh.length === 0) return
    this.resend((a) => a.resource === res.name && a.slot !== null && fresh.includes(routes.groupOf(a.slot)))
  }

  // ---- Reading ----

  /**
   * One answer to a copy of `a`, by 2.4's table. Only the latest copy's counts
   * (`client-sessions.1`). A LinkFault leaves the copy out on the link, which is then lost.
   */
  answer(link: Link, { attempt: a, copy, check, table }: SentCopy, told: Answer): void {
    // A version rides a done answer to a write, but for a skipped one and a bare mark's (SHAPES 7.5 field 4).
    if (told.code === DONE && a.kind === 'write' && told.version === null && !told.skipped) throw new LinkFault('a write\'s done with no version')
    if (told.code === DONE && a.kind === 'mark' && told.version !== null) throw new LinkFault('a bare mark\'s done with a version')
    // A batch's done carries its list, one version an item; a repeat's may have none (2.25).
    const many = told.code === DONE && a.items !== undefined && a.items.length > 1 ? a.items : null
    const list = many === null ? null : acksOf(many, told.result, (key, v, result) => new Ack(key, v, false, a.name, result))
    // What it wrote is seen and waited for at the newest: its own version is its last item's.
    const ans = list?.newest == null ? told : { ...told, version: list.newest }
    // An answer of a table removed since says nothing of the one its name has now (spec/DROP.md 3).
    const now = this.#opens.get(a.resource)
    const res = now !== undefined && (now.id === table || sameBytes(now.id, table)) ? now : undefined
    // A server holds every later link to the id the first check gave (`soft-directory.13`), so
    // one that names another took an ask that was not its own.
    if (ans.check !== null && res !== undefined && this.#opens.otherId(res, ans.check)) throw new LinkFault('a check\'s answer naming another resource id')
    link.asks.delete(ans.ask)
    // A check with no answer did not pass, as at a server whose app has not opened the resource yet
    // (`retry`; spec/HEAL.md 2.13), so the next copy there carries it again.
    if (check && ans.check === null) link.unchecked(a.resource, ans.code)
    const fresh = ans.check === null || res === undefined ? [] : this.#opens.learn(res, link, ans.check)
    // A position seen: a write's version, a conflict's current version (`positions.2`). A
    // fenced's current is a lock's token, a version of another row's write, maybe in another
    // slot or group: no position here (spec/SURFACE.md 5.16).
    const seen = ans.code === DONE ? ans.version : ans.code === FENCED ? null : ans.current
    if (seen !== null && res !== undefined && a.slot !== null) this.#reads.positions(res).see(a.slot, seen)
    // And each place a call's run wrote (spec/METHODS.md pick 20).
    if (ans.places != null && res !== undefined) this.#reads.positions(res).seeAll(ans.places)
    const routes = res?.routes ?? null
    const group = a.slot === null || routes === null ? null : routes.groupOf(a.slot)
    // A write's answer carries its group's grant, which holds until the next (5.19 pick 7).
    if (ans.grant !== undefined && ans.grant !== null && group !== null) {
      const g = this.#grantOf(a.resource, group)
      g.most = ans.grant
      this.#freed(g)
    }
    if (a.state === 'done' || !isLatest(copy, a)) return
    a.last = ans.code
    const onLine = this.#links.line !== null
    switch (ans.code) {
      case DONE:
        // A server that does not lead passes the copy on, and its `done` does not say so. With no leader
        // known it is asked who leads, or each later write would go through it too.
        if (!onLine && group !== null && res !== undefined && routes?.led(group) === false) this.#opens.check(res, link)
        a.stream.onWrote?.(wroteOf(a, ans), a.kind === 'call')
        if (a.kind === 'call') this.#end(a, true, ans.result?.value, false)
        else {
          const at = ans.version
          // A batch's Acks were read above, from its list; one of one item is its write's.
          const one = ackOf(a.key, ans, a.body, a.name)
          const ack = list?.acks ?? (a.items === undefined ? one : [one])
          // Under a selection here, its handle waits until the selection has its version. Off, it
          // ends at the answer. A write's key rides in its body; its text names the row.
          const [row] = a.key
          const wait = at === null || a.slot === null || row === undefined ? null : { res: a.resource, slot: a.slot, row, at, go: () => { a.end(true, ack) } }
          const waits = wait !== null && rule('subscribe.25', () => this.#behind.add(wait), false)
          this.#end(a, true, ack, false, waits)
        }
        return
      case GAP:
        // Again at once; a write with every lower open write of its stream, in order (`stream-numbers.6`).
        a.clear = true
        if (this.#waitsCall(a)) return this.#again(a, 0, true)
        for (const b of [a, ...(a.kind === 'call' ? [] : gapAgain(a, this.#open))]) this.#again(b, GAP_MS)
        return
      case RETRY: case NO_LEADER:
        if (notNow(routes, group, ans.code, link.address)) {
          a.clear = true
          if (group === null && ans.code === NO_LEADER) a.where = routes?.after(link.address) ?? null
          // Its check named another leader: it goes there at once, as the copies already waiting do.
          const found = !onLine && group !== null && fresh.includes(group)
          this.#again(a, ans.retryAfter ?? 0, !found)
          return
        }
        break
      case MOVED:
        if (group === null) a.where = ans.where
        else if (ans.where !== null && res !== undefined && routes?.moved(group, ans.where) === true) this.learned(res, [group])
        a.clear = true
        // The line has no other server to go to: there it waits, as `retry` does.
        this.#again(a, ans.retryAfter ?? 0, onLine)
        return
      case UNKNOWN:
        // Again as one refused `retry` goes (2.4, "The wait after `unknown`").
        this.#lost(a, () => refusal(a, ans, 'unknown'), true)
        return
      case WRONG_CLUSTER:
        // An ask with no check names an id alone, and a server whose app has not opened it yet
        // refuses that. It says nothing until a check here passed or was refused so too: it goes
        // again with one.
        if (!check && !link.known.has(a.resource) && !link.refused.has(a.resource)) {
          a.clear = true
          this.#again(a, 0, true)
          return
        }
        // This server has not the table open, and another may.
        if (!onLine && routes?.refused(link.address, a.refused ??= new Set()) === true) {
          a.clear = true
          if (a.slot === null) this.#elsewhere(a, link)
          this.#again(a, 0, true)
          return
        }
        // A failed check: the ask went no further, so its number is a hole on any copy; but a copy
        // before it may have been taken.
        this.#end(a, false, refusal(a, ans, a.unsure ? 'unknown' : 'refused'), true)
        return
      case DROPPED:
        // Its table took no more asks when this copy came (spec/DROP.md 3).
        this.#removed(a, a.unsure)
        if (res !== undefined) this.#net.dropped(res)
        return
    }
    // Another refusal: block 90's codes may have committed; so may an earlier copy, when a refusal
    // that adds no record (70 to 89, not now) answers a later one, and a call's lost ask, whatever
    // answers a later one. `bad-shape` is logged on a resend, so it is final on any copy, as `conflict` is.
    const outcome = (ans.code >= 90 && ans.code < 100) || (a.unsure && (a.kind === 'call' || neverLogged(ans.code))) ? 'unknown' : 'refused'
    this.#end(a, false, refusal(a, ans, outcome), leftOut(copy, a, ans.code))
    if (ans.code === LAPSED) this.#net.lapsed(a.stream)
  }

  /**
   * `a` goes again after `ms`; on the line at once, in the turn that took its answer, but a copy
   * refused `retry`, `no-leader` or `moved`, or a write's told `unknown` (`notNow`), which waits
   * the line wait. Off the line such a copy told a retry after of 0, or `unknown`, waits
   * `NOT_NOW_MS`, or less at a new leader (2.4). One behind a call waits for its end.
   */
  #again(a: Attempt, ms: number, notNow = false): void {
    if (a.state === 'done') return
    this.#notNow.delete(a)
    const line = this.#links.line !== null
    if (notNow && (line || ms === 0)) {
      ms = this.#waitsCall(a) ? Infinity : line ? this.#net.lineWait : NOT_NOW_MS
      if (ms > 0) this.#notNow.add(a)
    } else if (line) ms = 0
    a.state = 'again'
    a.at = this.#net.now + ms
    if (ms === 0) this.#net.poke()
  }

  /**
   * Whether no copy of `a` can be taken yet, however long it waits: it is a write, and a call
   * before it to its partition is open, whose run may still write (`stream-numbers.16`); or one
   * before it waits so (2.4, "The wait after not now").
   */
  #waitsCall(a: Attempt): boolean {
    return this.#open.some((b) => b.state !== 'done' && before(b, a) && ((a.kind !== 'call' && b.kind === 'call' && b.key[0] === a.key[0]) || b.at === Infinity))
  }

  /**
   * Ends `a`: its handle, and its number in its stream, a hole when it will never be in the log.
   * `waits`: its handle is told later (`subscribe.25`).
   */
  #end(a: Attempt, ok: boolean, value: unknown, hole: boolean, waits = false): void {
    if (a.state === 'done') return
    const { state, place } = a
    if (state === 'grant') this.#unwait(a)
    else if (place !== null) {
      place.out--
      a.place = null
    }
    a.state = 'done'
    this.#notNow.delete(a)
    // A call that did not end done may have written, as may anything that ended `unknown`.
    if (!ok && (a.kind === 'call' || (value as FeroError).outcome === 'unknown')) a.stream.onWrote?.(null, a.kind === 'call')
    if (state === 'lease') this.#unheld(a)
    const at = state === 'line' ? this.#line.indexOf(a) : -1
    if (at >= 0) this.#line.splice(at, 1)
    if (a.queued >= 0) {
      this.#queue.drop(a.queued)
      a.queued = -1
    }
    // An old life's number is forgotten with its life: it settles nothing in the new one; and one
    // in line was never kept.
    if (a.slot !== null && a.life === a.stream.life && state !== 'line') a.stream.settle(a.resource, a.slot, a.number, hole)
    if (place !== null) this.#freed(place)
    if (this.#notNow.size > 0) this.resend((b) => b.at === Infinity && before(a, b) && !this.#waitsCall(b))
    this.#net.outcomes.ended(a, ok, value)
    if (!waits) a.end(ok, value)
    this.#fromLine()
  }

  /**
   * Ends each attempt `which` names with no answer: outcome `unknown` once a copy of it left,
   * `refused` before. Its number is a hole, but told `unknown`, as its stream ended: that is forgotten with it.
   */
  drop(which: (a: Attempt) => boolean, code: string, detail: string, hint?: string): void {
    for (const a of this.#open) {
      if (a.state === 'done' || !which(a)) continue
      const error = new FeroError({ code, outcome: a.left ? 'unknown' : 'refused', resource: a.resource, key: keyOf(a), attempt: a.name, detail, ...(hint === undefined ? {} : { hint }) })
      this.#end(a, false, error, code !== 'unknown')
    }
  }

  /** `fero.drop()` removed the table of `resource` (spec/DROP.md 3): each attempt there that has no answer ends, as `drop` ends one. */
  removed(resource: string): void {
    for (const a of this.#open) if (a.state !== 'done' && a.resource === resource) this.#removed(a, a.left)
  }

  #removed(a: Attempt, unsure: boolean): void {
    this.#end(a, false, removed(a.resource, { outcome: unsure ? 'unknown' : 'refused', key: keyOf(a), attempt: a.name }), true)
  }

  /**
   * `link` is lost (2.4's last row). What waited on it while it dialed goes again as it was, to
   * the group's next guess, after 200 ms, no copy of it having been put. Of a group of one member,
   * those end as another is named, and it goes at once where that is so and its link is up, but after
   * a not-now wait if it was sent here. A write's copy out goes again at once to the group's next
   * guess, and a call's is lost with it (`#lost`).
   */
  lost(link: Link): void {
    for (const a of this.#open) {
      if (a.state !== 'wait' || a.wait !== link.id) continue
      a.wait = null
      this.#elsewhere(a, link)
      const only = this.#only(a)
      if (only !== null && only !== link.address && this.#links.isUp(only)) this.#again(a, 0, a.last === MOVED)
      else {
        this.#again(a, AGAIN_MS)
        if (only !== null) this.#notNow.add(a)
      }
    }
    for (const { attempt: a, copy } of link.asks.values()) {
      if (a === null || a.state === 'done' || copy !== a.copies - 1) continue
      this.#elsewhere(a, link)
      this.#lost(a, () => new FeroError({ code: 'unknown', outcome: 'unknown', resource: a.resource, key: keyOf(a), attempt: a.name, detail: 'its link was lost after a copy left' }))
    }
  }

  /**
   * `a`'s copy is lost with its server or its link: nobody can say whether it ran. A write goes
   * again, as itself. A call ends with `error`, its number a hole (`stream-numbers.14`); or, made
   * with `retry`, it is asked anew until its deadline: a new ask of the session now, under its next
   * number and call id (`methods.11`, `.13`), which ends the same handle.
   */
  #lost(a: Attempt, error: () => Error, notNow = false): void {
    if (a.kind !== 'call' || !unknownIsFinal()) return this.#again(a, 0, notNow)
    if (!asksAnew(a)) return this.#end(a, false, error(), true)
    if (!newNumber()) return this.#again(a, 0, notNow)
    this.#end(a, false, null, true, true)
    let { stream } = a
    while (stream.after !== null) stream = stream.after
    const b: Attempt = { ...a, ...under(stream, a.resource, a.slot), copies: 0, wait: null, unsure: true, refused: null }
    this.#open.push(b)
    this.#goes(b, -1)
    if (b.state === 'new') this.#again(b, 0, notNow)
  }

  /** `a`'s next copy does not go where `link` led: to the next guess at its group's leader, or a root call's next seed. */
  #elsewhere(a: Attempt, link: Link): void {
    if (a.slot === null) {
      a.turn++
      a.where = null
      return
    }
    const routes = this.#opens.get(a.resource)?.routes ?? null
    routes?.next(routes.groupOf(a.slot), link.address)
  }

  /** The only member of `a`'s group, as `Routes.only` has it, or null. */
  #only(a: Attempt): string | null {
    const routes = this.#opens.get(a.resource)?.routes ?? null
    return a.slot === null || routes === null ? null : routes.only(routes.groupOf(a.slot))
  }
}

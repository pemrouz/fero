// A step (spec/STEPS.md): a call on a row or a partition, whose handler acts alone there
// (`method-steps.1`). All it does goes down as questions of its slot leader (SHAPES 10.2), which
// judges them at the log end and puts them back, and keeps its last, its end.
//
// A **try** is one call of the handler. Each write it makes is checked and encoded at issue as a
// client's write is. A `get()`, or a write the handler awaits, is asked with every write the try has
// made so far. A write refused ends its handle and leaves the step, a batch whole. A failure that no
// one had read when the handler returned ends the call by its code, a write's that the end found
// among them. Where the resource has a check (check.ts), the end is asked for once each row it would
// leave has passed it, beside the row as the step found it. What a try holds that is let go, for a
// clash or because its call has gone, never settles, so nothing of it goes on.
//
// A step reaches nothing outside: a path past its partition is `cross-partition`, a method call and
// a wait `bad-arg` (`method-steps.9`), and one that waits for something else is ended by steps.ts.
import { rule } from '../../client/src/rule.ts'
import { CONFLICT, RULE_TIMEOUT } from '../../client/src/codec/code.ts'
import type { AskBody } from '../../client/src/codec/ask.ts'
import type { Step as KeyStep } from '../../client/src/codec/change.ts'
import type { Reader, Writer } from '../../client/src/codec/num.ts'
import { readSteps } from '../../client/src/codec/change.ts'
import { readValue } from '../../client/src/codec/value.ts'
import { type Parts, readPosition, versionText } from '../../client/src/codec/version.ts'
import { batchAtIssue } from '../../client/src/batch.ts'
import { freeze } from '../../client/src/data.ts'
import { FeroError, refused } from '../../client/src/error.ts'
import type { Printer } from '../../client/src/fault.ts'
import { NAMED, aborted, getArgs, leafAt, namedStep, rowsObject } from '../../client/src/get.ts'
import { type Ack, Handle, asHandle, ended } from '../../client/src/handle.ts'
import { depthOf, keyToRead, stepOf, textOf } from '../../client/src/key.ts'
import { roomAtIssue } from '../../client/src/room.ts'
import { TRIES, setFnAtIssue, valueFrom } from '../../client/src/setfn.ts'
import { nameBytes } from '../../client/src/size.ts'
import { wordOf } from '../../client/src/unread.ts'
import { IN_HANDLER, type Item, type Tally, ackOf, encodeWrite, itemAtIssue, optsOf, refusalOf } from '../../client/src/write.ts'
import { type Check, refusalBy } from '../check.ts'
import { type Look, READ, RESULT_ROOM, SAID, SAID_ROOM, putQuestion } from './ask.ts'
import { type Clock, type Handler, Running } from './ctx.ts'
import { type End, endedAs } from './end.ts'

/** Where a step runs: its call, its resource and its group, and the term its group's copy leads in. */
export interface At {
  readonly link: number
  readonly ask: number
  readonly name: string
  /** Its resource's number on the line. */
  readonly number: number
  readonly group: number
  readonly term: number
  /** Its resource's check, or null. */
  readonly check: Check | null
  /** The clock and the ids it is given, each noted (given.ts). */
  readonly given: Clock
  /** Where app code's throws go that nothing else hears. */
  readonly print: Printer
}

/** One write of a try: its item, encoded once, its key, and what reads the rows it changes, null for a touch. */
interface One { readonly body: AskBody, readonly key: readonly string[], readonly look: Look | null }
/** What one call of a verb made, all or none: a write, or a batch's; and its handle. */
interface Unit { readonly handle: Handle<unknown>, readonly writes: readonly One[], readonly batch: boolean }
/** A row a look read: its version unless the step wrote it, and its value; or what the steps of a path before `left` reach in it. */
interface Row { readonly at: Parts | null, readonly left: number, readonly value: unknown }
/** A read that waits for the next look, by the handler or, `own` false, by a `set(fn)`. */
interface Read extends Look { readonly own: boolean, readonly ok: (r: Reader) => void, readonly err: (e: unknown) => void }

const readRow = (r: Reader, path: readonly KeyStep[]): Row | null => {
  const kind = r.u8()
  if (kind === READ.gone) return null
  const at = kind === READ.wrote ? null : readPosition(r)
  return { at, left: path.length > 0 ? r.varint() : 0, value: readValue(r) }
}

/** The path a look asks for: `path`, or the whole row where a step has no UTF-8 form, which no field has. */
const asked = (path: readonly string[]): readonly string[] => path.every((s) => nameBytes(s) !== null) ? path : []

/** The rows `looks` read, each by its key's text. */
const readRows = (r: Reader, looks: readonly Look[]): Map<string, Row | null> => {
  const rows = new Map<string, Row | null>()
  for (const { room, key } of looks) {
    if (!room) rows.set(JSON.stringify(key), readRow(r, []))
    else for (let left = r.varint(); left > 0; left--) rows.set(JSON.stringify(readSteps(r)), readRow(r, []))
  }
  return rows
}

/** Every row of a room, by the last step of its key as text, in the order of those texts. */
const readRoom = (r: Reader): Record<string, unknown> => {
  const rows: [string, unknown][] = []
  for (let left = r.varint(); left > 0; left--) {
    const key = readSteps(r)
    rows.push([String(key[key.length - 1]), readRow(r, [])?.value])
  }
  rows.sort(([a], [b]) => (a < b ? -1 : 1))
  return rowsObject((put) => { for (const [key, value] of rows) put(key, value) })
}

/** One call of the handler. */
class Try extends Running {
  readonly #on: KeyStep
  readonly #print: Printer
  readonly #moved: () => void
  readonly #tally: Tally = { encodes: 0, frames: 0 }
  /** What it wrote and nothing refused, in order. */
  readonly #units: Unit[] = []
  #reads: Read[] = []
  /** Every handle it gave, and the first failure among them that nothing had read at the handler's return. */
  readonly #gave: Handle<unknown>[] = []
  #left: { readonly error: unknown } | null = null

  /** `moved` is told when it may have a question more. */
  constructor(name: string, clock: Clock, on: KeyStep, print: Printer, moved: () => void) {
    super(name, clock)
    this.#on = on
    this.#print = print
    this.#moved = moved
  }

  /** Whether it has a question: the end, a read, or a write its handler awaits. */
  get asks(): boolean { return this.end !== null || this.#reads.length > 0 || this.#units.some((u) => u.handle.awaited && !u.handle.settled) }

  /** Its next question's end, or null for a look: a `set(fn)` that no one awaited is waited for. */
  get ends(): End | null { return this.end?.kind === 'value' && this.#reads.length > 0 ? null : this.end }

  /** Its writes, and its reads. */
  get writes(): readonly Uint8Array[] { return this.#units.flatMap((u) => u.writes.map((w) => w.body.bytes)) }
  get reads(): readonly Look[] { return this.#reads }

  /** What reads each row its writes change. */
  get changes(): readonly Look[] {
    const looks = this.#units.flatMap((u) => u.writes.flatMap((w) => w.look ?? []))
    return [...new Map(looks.map((l) => [JSON.stringify(l), l])).values()]
  }

  /** Nothing of it goes on. */
  drop(): void {
    this.over = true
    this.#units.length = this.#reads.length = this.#gave.length = 0
    this.stop(this.handler)
  }

  protected settled(): void {
    // A read no one waited for ends with its handler; no one may be left to read that.
    for (const q of this.#reads) if (q.own) q.err(refused('aborted', this.name, { key: q.key.map(String), detail: 'get() waited past its handler\'s end', hint: 'Await the read before the handler returns.' }))
    this.#reads = this.#reads.filter((q) => !q.own)
    for (const h of this.#gave) h.whenLeft((error) => { this.#left ??= { error } })
    this.#failed()
    this.#moved()
  }

  /** A value whose handler left a failure unread is no value: the call ends by it (`error-shape.2`). */
  #failed(): void {
    if (this.#left !== null && this.end?.kind === 'value') this.end = { kind: 'error', error: this.#left.error }
  }

  protected given<T>(r: Handle<T> | Error): Handle<T> {
    const h = asHandle(this.name, r)
    this.#gave.push(h)
    return h
  }

  /** `cross-partition` for a `what` whose key does not begin with the step's partition (`method-steps.9`), else null. */
  #outside(what: string, rows: readonly unknown[]): FeroError | null {
    // Off, it goes down, and the kernel refuses a write there and stops on a read.
    if (rows[0] === this.#on || rule('method-steps.9', () => false, true)) return null
    return refused('cross-partition', this.name, {
      key: rows.map(textOf), detail: `${what} outside ${textOf(this.#on)}, which the method was called on`,
      hint: 'A method called on a row reads and writes there alone. Do work over several rows in a method called on the root, which calls this one.',
    })
  }

  #take(writes: readonly One[], batch: boolean, handle = new Handle<unknown>(this.name)): Handle<unknown> {
    this.#units.push({ handle, writes, batch })
    this.#moved()
    return handle
  }

  /** `items`, each its checks passed, as one unit. */
  #unit(items: readonly Item[], batch: boolean, handle?: Handle<unknown>): Handle<unknown> | FeroError {
    const writes: One[] = []
    for (const i of items) {
      const body = this.#outside('a write', i.key.rows) ?? encodeWrite(this.name, i, false, this.#tally)
      if (body instanceof FeroError) return body
      writes.push({ body, key: i.key.text, look: i.op?.kind === 'touch' ? null : { room: false, key: i.key.rows, path: [] } })
    }
    return this.#take(writes, batch, handle)
  }

  protected write(w: Item): Handle<Ack> | Error { return this.#unit([w], false) as Handle<Ack> | FeroError }

  protected batch(writes: unknown, opts: unknown): Handle<Ack[]> | Error {
    const b = batchAtIssue(this.name, writes, opts, this.#tally, IN_HANDLER)
    if (b instanceof FeroError) return b
    return b.items.length === 0 ? ended(this.name, true, []) : this.#unit(b.items, true) as Handle<Ack[]> | FeroError
  }

  protected room(steps: readonly unknown[], type: 'update' | 'remove', rows: unknown, opts: unknown): Handle<Ack> | Error {
    const r = roomAtIssue(this.name, steps, type, rows, opts, this.#tally)
    if (r instanceof FeroError) return r
    return this.#outside('a write', r.key.rows) ?? this.#take([{ body: r.body, key: r.key.text, look: { room: true, key: [this.#on], path: [] } }], false) as Handle<Ack>
  }

  /** `set(fn)`: a look, then `fn`, then its write. Nothing comes between them, so the write needs no guard and `fn` runs once a try. */
  protected setFn(steps: readonly unknown[], fn: (now: unknown) => unknown, opts: unknown): Handle<unknown> | Error {
    const { name } = this
    const key = setFnAtIssue(name, steps, opts)
    if (key instanceof FeroError) return key
    const out = this.#outside('a write', key.rows)
    if (out !== null) return out
    const handle = new Handle<unknown>(name)
    const no = (e: unknown): void => { handle.end(false, e) }
    void this.#place(key.rows, key.path, false, (value) => value).then((now) => {
      const made = valueFrom(name, key.text, fn, now, this.#print)
      if ('error' in made) return no(made.error)
      if (made.value === undefined) return handle.end(true, undefined)
      const o = optsOf(name, undefined)
      const w = o instanceof FeroError ? o : itemAtIssue(name, [...key.rows, ...key.path], 'update', made.value, o, IN_HANDLER)
      const u = w instanceof FeroError ? w : this.#unit([w], false, handle)
      if (u instanceof FeroError) no(u)
    }, no)
    return handle
  }

  protected call(_steps: readonly unknown[], method: unknown): FeroError {
    return refused('bad-arg', this.name, { detail: `${wordOf(method)}() called in a method called on a row`, hint: 'Call it in a method called on the root: this one acts alone, and waits for nothing but its own reads and writes.' })
  }

  protected get(steps: readonly unknown[], args: readonly unknown[]): Promise<unknown> {
    const { name } = this
    const no = (e: FeroError): Promise<never> => Promise.reject(e)
    const opts = getArgs(name, args, false)
    if (opts instanceof FeroError) return no(opts)
    if (opts.when !== null) return no(refused('bad-arg', name, { detail: 'get({ when }) in a method called on a row', hint: 'Read with get(): no one else writes there while the method runs, so there is nothing to wait for.' }))
    const room = steps.length === 1 && depthOf(name) === 2
    if (room && opts.version) return no(refused('bad-arg', name, { detail: 'get({ version: true }) of every row of a partition', hint: 'Call it on a row\'s lens: a partition has no version of its own.' }))
    const out = this.#outside('a read', steps.slice(0, 1).map(stepOf))
    if (out !== null) return no(out)
    const key = room ? { rows: [this.#on], path: [] } : keyToRead(name, steps)
    if (key instanceof FeroError) return no(key)
    if (opts.signal?.aborted === true) return no(aborted(name, [...key.rows, ...key.path], false, null))
    if (this.handler.over()) return no(refused('aborted', name, { key: key.rows.map(String), detail: 'get() after its handler ended', hint: 'Read before the handler returns.' }))
    if (room) return this.#read({ room, key: key.rows, path: [] }, true, readRoom)
    return this.#place(key.rows, key.path, true, (value, row) => {
      if (!opts.version || row === null) return value
      return Object.freeze({ value, version: row.at === null ? undefined : versionText(row.at.epoch, row.at.seq) })
    })
  }

  /** A read of `path` in the row `key`, `of` taking the value there and the row. */
  #place<T>(key: readonly KeyStep[], path: readonly string[], own: boolean, of: (value: unknown, row: Row | null) => T): Promise<T> {
    const down = asked(path)
    return this.#read({ room: false, key, path: down }, own, (r) => {
      const row = readRow(r, down)
      const value = row === null ? undefined : leafAt(freeze(row.value), path.slice(down.length - row.left))
      if (value === NAMED) throw namedStep(this.name, [...key, ...path])
      return of(value, row)
    })
  }

  /** A read for the next look, `of` making its value of what comes back. */
  #read<T>(look: Look, own: boolean, of: (r: Reader) => T): Promise<T> {
    const p = new Promise<T>((ok, err) => {
      this.#reads.push({ ...look, own, err, ok: (r) => { try { ok(of(r)) } catch (e) { err(e) } } })
    })
    p.catch(() => {})
    this.#moved()
    return p
  }

  /** Its question stood, its writes in it: each one's result, then, for a look, each read's rows. */
  stands(r: Reader): void {
    for (const u of this.#units) {
      const acks = u.writes.map((w) => ackOf(w.key, { version: null, skipped: false, result: { value: readValue(r) } }, w.body, null))
      u.handle.end(true, u.batch ? acks : acks[0])
    }
    const reads = this.#reads
    this.#reads = []
    for (const q of reads) q.ok(r)
  }

  /** Its write `at` was refused: its handle ends and it leaves the step. False when the handler was told that it stood, so the try is no good. */
  refused(at: number, code: number, current: Parts | null): boolean {
    let first = 0
    const k = this.#units.findIndex((u) => (first += u.writes.length) > at)
    const u = this.#units[k]
    if (u === undefined) throw new Error(`fero: write ${at} refused of a step that has not made it`)
    if (u.handle.settled) return false
    this.#units.splice(k, 1)
    const { key, body } = u.writes[at - first + u.writes.length] as One
    u.handle.end(false, refusalOf({ code, current, reason: null }, { outcome: 'refused', resource: this.name, key }, body))
    this.#failed()
    return true
  }
}

/** A step's words for `rule-timeout`. */
const WAITED = 'the method was called on a row and waits for something outside its own reads and writes: do that work in a method called on the root, or write down in the row what is to be done'

/** One call, from its item to its last question. */
export class Step {
  readonly at: At
  readonly #handler: Handler | undefined
  readonly #arg: unknown
  readonly #path: readonly KeyStep[]
  readonly #moved: () => void
  /** The ids it was given: each try is given the same, in their order. */
  readonly #ids: Uint8Array[] = []
  #tries = 0
  #try: Try | null = null
  /** Whether its next question is its try's first, so that the kernel's watch starts with it. */
  #first = true
  /** Whether the question asked had its writes in it. */
  #keeps = true
  /** Whether the rows its try would leave have passed its resource's check. */
  #passed = false
  /** What its look's answer takes when it did not fit, else 0. */
  room = 0
  /** Whether nothing more is owed: its end kept, or its call gone. */
  over = false

  /** `handler` is none for a call to be denied; `path` is the call's row steps, then its path; `moved` is told when it may have a question more. */
  constructor(at: At, handler: Handler | undefined, arg: unknown, path: readonly KeyStep[], moved: (s: Step) => void) {
    this.at = at
    this.#handler = handler
    this.#arg = arg
    this.#path = path
    this.#moved = () => { moved(this) }
  }

  /** The first step of its key: the partition it acts alone in. */
  get on(): KeyStep { return this.#path[0] as KeyStep }

  #begin(): Try {
    let made = 0
    const { given, name, print } = this.at
    const clock: Clock = { now: () => given.now(), id: () => this.#ids[made++] ?? (this.#ids[made - 1] = given.id()) }
    this.#first = true
    this.#passed = false
    return this.#try = new Try(name, clock, this.on, print, this.#moved)
  }

  /** Ends it at once, its handler never called. */
  deny(code: number, reason: string): void { this.#begin().deny(code, reason) }

  /** Calls its handler, unless it was denied. */
  start(): void { if (this.#try === null) this.#begin().start(this.#handler as Handler, this.#arg, this.#path) }

  get started(): boolean { return this.#try !== null }
  get asks(): boolean { return this.#try?.asks === true }
  /** Whether its next question is its end, so that the step after it may go behind it. */
  get ends(): boolean { return (this.#try?.ends ?? null) !== null && this.#unchecked === null }

  /** What reads the rows its end would change, when they have not passed the check yet; else null. */
  get #unchecked(): readonly Look[] | null {
    if (this.at.check === null || this.#passed || this.#try?.ends?.kind !== 'value') return null
    const looks = this.#try.changes
    return looks.length === 0 ? null : looks
  }

  /** Its question, put in `w`; gives the bytes what is said to it may take. */
  put(w: Writer, behind: boolean): number {
    const t = this.#try as Try, of = { link: this.at.link, ask: this.at.ask }
    const rows = this.#unchecked
    if (rows !== null) {
      // The rows as it found them, then as it would leave them.
      putQuestion(w, { ...of, first: this.#first, behind, end: null }, [], rows)
      putQuestion(w, { ...of, first: false, behind: true, end: null }, t.writes, rows)
      return this.room + 2 * SAID_ROOM + RESULT_ROOM * t.writes.length
    }
    const end = t.ends === null ? null : endedAs(t.ends)
    // Beside a code, a value's that the codec does not take among them, no write is kept.
    this.#keeps = (end?.code ?? 0) === 0
    const writes = this.#keeps ? t.writes : []
    putQuestion(w, { ...of, first: this.#first, behind, end }, writes, t.reads)
    return this.room + SAID_ROOM + RESULT_ROOM * writes.length
  }

  /** What the kernel said to its question, or to the two that read its rows for the check. */
  said(r: Reader): void {
    const t = this.#try as Try, rows = this.#unchecked
    if (rows === null) {
      if (this.#stands(t, r)) {
        const last = t.ends !== null
        if (this.#keeps) t.stands(r)
        if (last) this.lose()
      }
      return
    }
    const was = this.#stands(t, r) ? readRows(r, rows) : null, { room } = this
    const stood = this.#stands(t, r)
    if (stood) t.stands(r)
    const is = stood ? readRows(r, rows) : null
    this.room += room
    if (was !== null && is !== null) this.#check(t, was, is)
  }

  /** Its end's check, of each row it changes: a refusal ends its call, and nothing of it lands. */
  #check(t: Try, was: ReadonlyMap<string, Row | null>, is: ReadonlyMap<string, Row | null>): void {
    this.#passed = true
    for (const k of new Set([...was.keys(), ...is.keys()])) {
      const now = was.get(k) ?? null, next = is.get(k) ?? null
      // One it only read, in its partition's room, or one never there.
      if (next === null ? now === null : next.at !== null) continue
      const no = refusalBy(this.at.check as Check, freeze(next?.value), freeze(now?.value), this.at.name, this.at.print)
      if (no !== null) return t.deny(no.code, no.reason)
    }
  }

  /** Whether the next of what the kernel said is that a question stood; if not, what it said is done. */
  #stands(t: Try, r: Reader): boolean {
    const what = r.u8()
    if (what === SAID.skipped) return false
    if (what === SAID.short) {
      this.room = r.varint()
      return false
    }
    this.#first = false
    this.room = 0
    if (what === SAID.stands) return true
    if (what === SAID.refused) {
      const at = r.varint(), code = r.u8(), current = r.u8() === 0 ? null : readPosition(r)
      if (!t.refused(at, code, current)) this.#again()
    } else if (what === SAID.clash) this.#again()
    else if (what === SAID.late) this.lose()
    else throw new Error(`fero: call 10 said ${what} to a question`)
    return false
  }

  /**
   * A clash (`method-steps.6`): the handler runs again from its start, and the try before is let go.
   * After eight the call is refused `conflict`.
   */
  #again(): void {
    this.#try?.drop()
    this.#try = null
    // Off, the first clash refuses it.
    if (++this.#tries < rule('method-steps.6', () => TRIES, 1)) this.start()
    else this.deny(CONFLICT, `${this.#tries} tries, each beaten by another write to ${textOf(this.on)}`)
  }

  /** It waits for something outside: ended `rule-timeout`. */
  waited(): void { this.#try?.deny(RULE_TIMEOUT, WAITED) }

  /** Nothing more of it: its call has its answer, or gets none from here. */
  lose(): void {
    this.over = true
    this.#try?.drop()
  }
}

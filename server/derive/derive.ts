// The deriver's loop (server/derive/DESIGN.md 2.1, 2.7): `start()` runs a deriver's lives one
// after another until `stop()` or a stop for good.
//
// A life reads its cursors (marks.ts), makes its issuer (issue.ts) and its reader (reader.ts),
// then runs `fn` once for each change record the reader queues: it awaits `fn`
// (`derive-loop.2`), then tells the issuer the record ran, so its done mark follows. The writes
// `fn` makes with `{ from: e }` go to the issuer and are not awaited, but no record starts while
// as many wait for their answers as a client may hold (`srchi-marks.13`).
//
// A life ends at its first failure: a marked write's or a done mark's (the issuer's), `fn`'s
// throw, a SUB the server ended, a batch that does not read, or a start that fails. It
// closes its SUBs, stops its issuer, prints one line, and after a pause the next life starts
// from the marks (`derive-loop.9`), so no output is lost. `END expired` is the one end with its
// own path: the marks are read again at once (`derive-loop.6`), and, if that read is below the
// cut, again once a fresh point of the target is reached, since this server's copies may lag; a
// point not reached ends the life as a failure. At or past the source's earliest kept record the
// reader jumps there and goes on (`.7`), else it stops for good, never skipping a record (`.8`).
// A name part another name holds stops it for good too.
//
// No timer: the pause ends at the first tick at or past its end, and the shell ticks the loop.
import { rule } from '../../client/src/rule.ts'
import { type Client } from '../../client/src/client.ts'
import { type Resource } from '../../client/src/opens.ts'
import { FROM, type Issued } from '../../client/src/write.ts'
import { EXPIRED, codeName } from '../../client/src/codec/code.ts'
import { FeroError, refused } from '../../client/src/error.ts'
import { type Printer } from '../../client/src/fault.ts'
import { mono } from '../../client/src/world.ts'
import { type Step } from '../../client/src/codec/change.ts'
import { recOf } from '../../client/src/fold.ts'
import type { Entry, Version } from '../../client/src/types.ts'
import type { Runner } from '../types.ts'
import { versionText } from '../../client/src/codec/version.ts'
import { type End } from '../../client/src/codec/flow.ts'
import { Issuer, OutStreams, namePart } from './issue.ts'
import { type Cursors, type Local, restart } from './marks.ts'
import { type Feed, type Rec, SourceReader, type Source } from './reader.ts'
import { type Around, Rows } from './rows.ts'

/** The pause between a life's end and the next life's start (a guess). */
export const PAUSE_MS = 100

/** One source record, as `fn` gets it: an entry as `changes()` gives it, and what a write `{ from: e }` tells. */
export interface Given extends Entry { readonly [FROM]: (w: Issued) => unknown }

/** What a deriver runs on: its seams over a server's main thread (`index.ts`). */
export interface StartOpts {
  /** The client's step object, which holds the reader's streams. */
  client: Client
  /** The target, as the step object holds it. */
  target: Resource
  /** The local copies' reads (marks.ts). */
  local: Local
  source: Source
  /** Call 3. */
  feed: Feed
  fn: (e: Given, rows?: Around) => unknown
  /** With `rows: true`, whether the source's rows are in groups: `fn` is given the row after and before each record (2.10). */
  grouped?: boolean | null
  /** In development, hears of each read of `e.value` on a record that wrote a part of a row (`derive-rows.3`). */
  partRead?: (() => void) | undefined
  /** The reader name. */
  name: string
  /** The fault printer, for `fn`'s throw. */
  print: Printer
  /** Takes the loop's one-line prints; stderr by default. */
  say?: (line: string) => void
}

/** Why a life ended. */
type Over = { readonly kind: 'stop' } | { readonly kind: 'fail', readonly error: unknown } | { readonly kind: 'expired', readonly end: End }

/** What a start that failed does next: try again after the pause, or stop for good. */
type Again = 'again' | 'stopped'

const message = (e: unknown): string => (e instanceof Error ? e.message : String(e))

/** `e` for record `r` of `source`, with the issuer's hook; `partRead` hears of a read of `value` where the record wrote a part of a row. */
const entryOf = (source: string, r: Rec, hook: (w: Issued) => unknown, partRead: (() => void) | undefined): Given => {
  const c = r.change
  const rec = recOf(c)
  const part = c.path.length > 0 || c.at !== null
  const e = {
    rec,
    value: c.type === 'update' && !part ? rec.value : undefined,
    partition: String(c.rows[0] as Step),
    version: versionText(0, r.q) as Version,
    time: r.time,
    source,
    [FROM]: hook,
  }
  if (part && partRead !== undefined) rule('derive-rows.3', () => { Object.defineProperty(e, 'value', { get: partRead, enumerable: false }) })
  return Object.freeze(e)
}

/** A deriver: its lives, one after another. */
export class Loop implements Runner {
  readonly #o: StartOpts
  readonly #say: (line: string) => void
  readonly #h: bigint
  readonly #streams: OutStreams
  /** The source's rows, kept from one life to the next. */
  readonly #rows: Rows | null
  #reader: SourceReader | null = null
  #stopping = false
  /** Ends the running life. */
  #over: ((o: Over) => void) | null = null
  #pause: { readonly until: number, readonly go: () => void } | null = null
  /** Who waits on something that `stop()` ends: each told once, and dropped when its wait settles. */
  readonly #halts = new Set<() => void>()
  /** Where the last life read, per source slot. */
  #lastRead: ReadonlyMap<number, number> = new Map()
  /** Resolves once the loop has stopped. */
  readonly done: Promise<void>
  /** Lives started, those that stopped for good with `expired`, and jumps past an `expired` end. */
  readonly counts = { lives: 0, expired: 0, jumps: 0 }

  constructor(o: StartOpts) {
    this.#o = o
    this.#say = o.say ?? ((line) => { console.error(line) })
    this.#h = namePart(o.name)
    this.#streams = OutStreams.of(o.client, this.#h)
    this.#rows = typeof o.grouped === 'boolean' ? new Rows(o.grouped, (e) => { o.print('deriver', e) }) : null
    this.done = this.#run()
  }

  get lag(): number { return this.#reader?.lag ?? 0 }

  /** The shell's tick: the pause ends at the first tick at or past its end. Gives whether it ended one. */
  tick(now: number): boolean {
    const p = this.#pause
    if (p === null || now < p.until) return false
    this.#pause = null
    p.go()
    return true
  }

  /** When the pause ends, for a shell that steps a server only when it needs one; null with no pause. */
  get due(): number | null { return this.#pause?.until ?? null }

  stop(): Promise<void> {
    this.#stopping = true
    for (const h of this.#halts) h()
    this.#halts.clear()
    this.#over?.({ kind: 'stop' })
    const p = this.#pause
    this.#pause = null
    p?.go()
    return this.done
  }

  /** `fero.drop()` removed the table of `name`, the source or the target: it stops for good. */
  removed(name: string): void {
    if (this.#stopping) return
    this.#say(`fero: the deriver ${this.#o.name} into ${this.#o.target.name} stopped: ${name} was removed by fero.drop()`)
    void this.stop()
  }

  async #run(): Promise<void> {
    /** A start already read: after `expired`, the life that jumps. */
    let next: Cursors | null = null
    /** Whether the last life failed, so the next may start where it read (`derive-loop.9`'s off form). */
    let failed = false
    while (!this.#stopping) {
      let r = next
      next = null
      if (r === null) {
        const got = this.#start()
        if (got === 'stopped') return
        if (got === 'again') {
          await this.#sleep()
          continue
        }
        r = got
        if (failed) {
          // Off, the next life starts where the last one read, over the marks (K16).
          const marks = r
          r = rule('derive-loop.9', () => marks, this.#readOver(marks))
        }
      }
      failed = false
      this.#rows?.start(r)
      const over = await this.#life(r)
      if (over.kind === 'stop') return
      if (over.kind === 'fail') {
        this.#say(`fero: the deriver ${this.#o.name} into ${this.#o.target.name} ended a life: ${message(over.error)}; the next starts from its marks`)
        failed = true
        await this.#sleep()
        continue
      }
      const got = await this.#expired(over.end)
      if (got === 'stopped') return
      if (got === 'again' || got === 'failed') {
        // A fresh point not reached ends the life as a failure, as `derive-loop.9` reads one.
        failed = got === 'failed'
        await this.#sleep()
        continue
      }
      this.counts.jumps++
      next = got
    }
  }

  /** The marks' cursors, each raised to where the last life read. */
  #readOver(marks: Cursors): Cursors {
    const c = new Map(marks)
    for (const [s, q] of this.#lastRead) if (BigInt(q) > (c.get(s) ?? 0n)) c.set(s, BigInt(q))
    return c
  }

  /** A life's start (marks.ts): its cursors, or what to do when it fails. */
  #start(): Cursors | Again {
    try {
      return restart(this.#o.target.name, this.#o.name, this.#h, this.#o.local)
    } catch (e) {
      // Another name holds the name part: this name never derives here.
      if (e instanceof FeroError && e.code === 'config') {
        this.#say(`fero: the deriver ${this.#o.name} into ${this.#o.target.name} stopped: ${e.message}`)
        return 'stopped'
      }
      this.#say(`fero: the deriver ${this.#o.name} into ${this.#o.target.name} could not start a life: ${message(e)}; it tries again`)
      return 'again'
    }
  }

  /** `p`, or `'stopped'` once `stop()` is called; nothing of it stays behind once it settles. */
  #orStop<T>(p: Promise<T>): Promise<T | 'stopped'> {
    if (this.#stopping) return Promise.resolve('stopped')
    return new Promise<T | 'stopped'>((ok, err) => {
      const halt = (): void => { ok('stopped') }
      this.#halts.add(halt)
      p.then((v) => {
        this.#halts.delete(halt)
        ok(v)
      }, (e: unknown) => {
        this.#halts.delete(halt)
        err(e)
      })
    })
  }

  #stopped(): FeroError { return refused('closed', this.#o.target.name, { detail: 'the deriver stopped' }) }

  /** The pause before the next life: until a tick at or past its end, or `stop()`. */
  #sleep(): Promise<void> {
    if (this.#stopping) return Promise.resolve()
    return new Promise<void>((go) => { this.#pause = { until: mono() + PAUSE_MS, go } })
  }

  /** One life, from its cursors to its end (2.1). */
  async #life(cursors: Cursors): Promise<Over> {
    this.counts.lives++
    const o = this.#o
    let ended: Over | null = null
    let settle: (x: Over) => void = () => undefined
    const over = new Promise<Over>((ok) => { settle = ok })
    /** The one wait in flight, told when the life ends: no waiter outlives its wait. */
    let waiter: (() => void) | null = null
    const finish = (x: Over): void => {
      if (ended !== null) return
      ended = x
      settle(x)
      const w = waiter
      waiter = null
      w?.()
    }
    /**
     * `p`'s value or error, or null once the life has ended. `p` is heard either way: a rejection
     * nobody hears ends the server's process.
     */
    const wait = <T>(p: PromiseLike<T>): Promise<{ v: T } | { e: unknown } | null> => new Promise((done) => {
      const me = (): void => { done(null) }
      if (ended === null) waiter = me
      else me()
      p.then((v) => {
        if (waiter === me) waiter = null
        done({ v })
      }, (e: unknown) => {
        if (waiter === me) waiter = null
        done({ e })
      })
    })
    this.#over = finish
    if (this.#stopping) finish({ kind: 'stop' })
    const iss = new Issuer({
      client: o.client, target: o.target, name: o.name, streams: this.#streams,
      end: (e) => { finish({ kind: 'fail', error: e }) }, say: this.#say, marked: (s, d) => { this.#rows?.marked(s, d) },
    })
    // A stop ends the issuer in the same turn, so a write fn makes right after it is not sent (2.1).
    this.#over = (x) => {
      finish(x)
      if (x.kind === 'stop') iss.stop(this.#stopped())
    }
    let reader: SourceReader | null = null
    try {
      // The reader's first end ends the life at once, even while fn runs.
      if (ended === null) {
        reader = new SourceReader({
          feed: o.feed, source: o.source, cursors, rows: this.#rows, queued: (s, q) => { iss.queued(s, q) },
          stopped: (x) => {
            if (x.kind === 'end') {
              finish(x.end.code === EXPIRED ? { kind: 'expired', end: x.end } : { kind: 'fail', error: this.#ended(x.end) })
              return
            }
            // A batch that does not read is no answer of the server's: only its END says expired
            // (`subscribe.21`). Off, the life takes the fault for one.
            finish(rule<Over>('subscribe.21', () => ({ kind: 'fail', error: x.error }), { kind: 'expired', end: { sub: 0, code: EXPIRED, where: null, earliest: [] } }))
          },
        })
      }
    } catch (e) {
      finish({ kind: 'fail', error: e })
    }
    this.#reader = reader
    while (ended === null && reader !== null) {
      const next = await wait(reader.next())
      // The life may end between the reader's answer and here: then the record does not run.
      if (ended !== null || next === null || 'e' in next) break
      const x = next.v
      // A stop: the reader has ended the life already.
      if (!('s' in x)) break
      const hook = iss.begin(x.s, x.q)
      let p: unknown
      try {
        p = o.fn(entryOf(o.source.name, x, hook, o.partRead), this.#rows?.run(x))
      } catch (e) {
        o.print('deriver', e)
        finish({ kind: 'fail', error: e })
        break
      }
      // Off, fn is not awaited: the next record runs at once.
      const ran = await wait(Promise.resolve(rule('derive-loop.2', () => p, undefined)))
      if (ran !== null && 'e' in ran) {
        o.print('deriver', ran.e)
        finish({ kind: 'fail', error: ran.e })
      }
      if (ended !== null) break
      iss.end()
      iss.ran(x.s, x.q, reader.lag === 0)
      const room = iss.room()
      if (room !== null) await wait(room)
    }
    const why = ended ?? await over
    reader?.close()
    if (reader !== null) this.#lastRead = reader.place()
    iss.stop(why.kind === 'fail' ? why.error : why.kind === 'stop'
      ? this.#stopped()
      : refused('expired', o.source.name, { detail: 'the source no longer keeps records the deriver has not read' }))
    this.#over = null
    this.#reader = null
    if (why.kind === 'expired') this.#say(`fero: the deriver ${o.name} into ${o.target.name} ended a life: ${o.source.name} no longer keeps records from its place; it reads its marks again`)
    return why
  }

  /** A SUB the server ended with any code but `expired`. */
  #ended(end: End): FeroError {
    const code = codeName(end.code) ?? 'internal'
    return refused(code, this.#o.source.name, { detail: `the server ended the deriver's subscription, code ${end.code}` })
  }

  /**
   * `END expired` (2.7): the marks read again, then a jump, or a stop for good. A read below the
   * cut is made again once a fresh point of the target is reached, since this server's copies may
   * lag (2.7); a point not reached, or one that cannot be asked, ends the life as a
   * failure (`'failed'`).
   */
  async #expired(end: End): Promise<Cursors | Again | 'failed'> {
    // Off, it stops at once: the marks are not read again.
    if (!rule('derive-loop.6', () => true, false)) return this.#stopExpired()
    let got = this.#start()
    if (got === 'stopped' || got === 'again') return got
    const cut = end.earliest ?? []
    // The rows must stand past the cut too: the records they are made of are gone (2.10).
    const at = (r: Cursors): boolean => cut.every(({ slot, at }) => (r.get(slot) ?? 0n) >= BigInt(at.seq) && (this.#rows === null || (this.#rows.place().get(slot) ?? 0) >= at.seq))
    // Off, a read below the cut stops for good, though the copies it came from may lag.
    if (!at(got) && rule('derive-loop.6', () => true, false)) {
      let reached: boolean | 'stopped'
      try {
        reached = await this.#orStop(this.#o.local.point())
      } catch (e) {
        // A point the main thread refuses to ask (the target closed under the deriver, say) is
        // not reached either: the life fails, and the next starts from its marks.
        if (this.#stopping) return 'stopped'
        this.#say(`fero: the deriver ${this.#o.name} into ${this.#o.target.name} ended a life: no fresh point of ${this.#o.target.name}: ${message(e)}; the next starts from its marks`)
        return 'failed'
      }
      if (reached === 'stopped') return 'stopped'
      if (!reached) {
        this.#say(`fero: the deriver ${this.#o.name} into ${this.#o.target.name} ended a life: no fresh point of ${this.#o.target.name} to read its marks at; the next starts from its marks`)
        return 'failed'
      }
      got = this.#start()
      if (got === 'stopped' || got === 'again') return got
    }
    const past = at(got)
    if (past) {
      // Off, it stops even at or past the earliest kept record.
      return rule('derive-loop.7', () => true, false) ? got : this.#stopExpired()
    }
    // Off, it jumps to the earliest kept record, skipping what it never read.
    if (!rule('derive-loop.8', () => true, false)) {
      const cursors = new Map(got)
      for (const { slot, at } of cut) if (BigInt(at.seq) > (cursors.get(slot) ?? 0n)) cursors.set(slot, BigInt(at.seq))
      return cursors
    }
    return this.#stopExpired()
  }

  #stopExpired(): 'stopped' {
    this.counts.expired++
    this.#say(`fero: the deriver ${this.#o.name} into ${this.#o.target.name} stopped (expired): ${this.#o.source.name} no longer keeps records it has not run${this.#rows === null ? '' : ', or the ones its rows are made of'}`)
    return 'stopped'
  }
}

/** Starts a deriver on its seams: its first life begins at once. */
export const start = (o: StartOpts): Loop => new Loop(o)

/** The options `derive()` takes: the reader name, and whether `fn` is given rows; or a FeroError `bad-arg`. */
export const options = (source: unknown, target: { readonly name: string }, fn: unknown, opts: unknown = {}): { name: string, rows: boolean } | FeroError => {
  const later = (detail: string): FeroError => refused('bad-arg', target.name, { detail, hint: 'It is not built yet: derive(source, target, fn) with a name, from earliest.' })
  if (Array.isArray(source)) return later('derive() over several sources')
  if (typeof fn !== 'function') return later('derive() with no fn: the view form')
  if (opts === null || typeof opts !== 'object' || Array.isArray(opts)) return refused('bad-arg', target.name, { detail: 'derive() options that are not an object' })
  const o = opts as Readonly<Record<string, unknown>>
  for (const k of Object.keys(o)) {
    if (k === 'name' || k === 'from' || k === 'rows') continue
    return later(`derive() with the option ${k}`)
  }
  if (o['from'] !== undefined && o['from'] !== 'earliest') {
    return o['from'] === 'latest' ? later('derive() from latest') : refused('bad-arg', target.name, { detail: `derive() from ${String(o['from'])}`, hint: 'Give from as earliest, or leave it out.' })
  }
  const rows = o['rows'] ?? false
  if (typeof rows !== 'boolean') return refused('bad-arg', target.name, { detail: 'derive() with a rows that is not true or false', hint: 'Give rows: true for the source\'s row after and before each record.' })
  const name = o['name'] ?? target.name
  if (typeof name !== 'string' || name === '') return refused('bad-arg', target.name, { detail: 'a reader name that is not a string, or is empty' })
  try {
    namePart(name)
  } catch {
    return refused('bad-arg', target.name, { detail: 'a reader name with no UTF-8 form' })
  }
  return { name, rows }
}

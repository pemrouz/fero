// The deriver's issuer (server/derive/DESIGN.md 2.2, 2.5, 2.6): one life's marked writes and done
// marks, sent through the client's step object.
//
// A reader name has a name part `h`, 50 bits of its hash. Each source slot `s` has two streams,
// the same in every life and process. `sid(h, s)` holds the marked writes: a write `fn` makes for
// record `q` is numbered `q × 256 + w`, `w` its place among the record's writes to that output
// slot. `hid(h, s)`, the done stream, holds bare marks at the name's home slot alone: `d × 256 +
// 255` once the life has run record `d` of `s` and every write of each record of `s` it ran up to
// `d` is answered.
//
// Writes are not awaited by the loop. A refusal on the row, `conflict`, `absent-row` or a shape
// check's `bad-shape`, is final and raises the mark: its handle rejects, and if nobody awaited
// it, it prints one line. Any other failure ends the life, so the record runs again from the
// done marks and no output is lost.
import { rule } from '../../client/src/rule.ts'
import { type Client } from '../../client/src/client.ts'
import { type Resource } from '../../client/src/opens.ts'
import { type Stream } from '../../client/src/stream.ts'
import { type Ack, Handle } from '../../client/src/handle.ts'
import { type Issued } from '../../client/src/write.ts'
import { FeroError, refused } from '../../client/src/error.ts'
import { clean } from '../../client/src/fault.ts'
import { Queue } from '../../client/src/queue.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { putUtf8, utf8Len } from '../../client/src/codec/text.ts'
import { MARK_STREAM } from '../../client/src/codec/record.ts'
import { SLOTS, slotOfStep, slotOfText } from '../../client/src/codec/slot.ts'
import { type Step } from '../../client/src/codec/change.ts'

/** How many marked writes one record may make to one output slot (`srchi-marks.10`). */
export const WRITES_MAX = 256

/** How many records run between two done marks while the reader is behind (a dial). */
export const DONE_EVERY = 64

/** The low 50 bits: a stream's bit 62 is the done stream's. */
const NAME_MASK = (1n << 50n) - 1n
/** Bit 62 of a stream: a source slot's done stream. */
const DONE_STREAM = 1n << 62n
/** Bit 50 of a name part, which call 6's form 5 reads a name's done streams with. */
export const DONE_PART = 1n << 50n
const FNV_START = 0xcbf29ce484222325n
const FNV_PRIME = 0x100000001b3n
const U64 = (1n << 64n) - 1n

/** A reader name's name part: the low 50 bits of FNV-1a 64 over its UTF-8 (2.2). A name with no UTF-8 form is refused. */
export const namePart = (name: string): bigint => {
  const w = new Writer()
  putUtf8(w, name, utf8Len(name))
  let h = FNV_START
  for (let i = 0; i < w.n; i++) h = ((h ^ BigInt(w.b[i] as number)) * FNV_PRIME) & U64
  return h & NAME_MASK
}

/** The stream of a reader's source slot `s`: bit 63, the name part, the slot (`stream-numbers.1`; SHAPES 7.5 field 5). */
export const sid = (h: bigint, s: number): bigint => {
  if (!(Number.isInteger(s) && s >= 0 && s < SLOTS)) throw new RangeError(`fero: a source slot below 4,096, not ${s}`)
  return MARK_STREAM | ((h & NAME_MASK) << 12n) | BigInt(s)
}

/** The done stream of a reader's source slot `s`: its stream with bit 62 set, for bare marks at home alone. */
export const hid = (h: bigint, s: number): bigint => sid(h, s) | DONE_STREAM

/** The home slot of a reader name, which its done marks go to: the slot of its text. */
export const homeSlot = (name: string): number => slotOfText(name)

/** Each client's streams, by name part (`OutStreams.of`). */
const held = new WeakMap<Client, Map<bigint, OutStreams>>()

/**
 * The streams of one reader in one process, one per source slot, made at their first use and
 * kept across its lives. Each new issuer starts each kept stream again under its own id, so its
 * first ask to each slot names 0 before it (`stream-numbers.3`).
 */
export class OutStreams {
  readonly h: bigint
  readonly #client: Client
  readonly #kept = new Map<number, Stream>()
  /** Each source slot's done stream, made at its first use and kept as the others are. */
  readonly #done = new Map<number, Stream>()
  /** The issuer of the running life, which must stop before the next starts (pick 20). */
  live: Issuer | null = null

  constructor(client: Client, h: bigint) {
    this.#client = client
    this.h = h & NAME_MASK
  }

  /**
   * A name part's streams on `client` (pick 4): one set a client and name part, so a runner
   * started after another stopped takes the streams it made, whose ids the client holds for them.
   */
  static of(client: Client, h: bigint): OutStreams {
    let mine = held.get(client)
    if (mine === undefined) held.set(client, mine = new Map())
    const part = h & NAME_MASK
    let s = mine.get(part)
    if (s === undefined) mine.set(part, s = new OutStreams(client, part))
    return s
  }

  /** Source slot `s`'s stream. */
  get(s: number): Stream {
    let st = this.#kept.get(s)
    if (st === undefined) {
      st = this.#client.stream(sid(this.h, s))
      this.#kept.set(s, st)
    }
    return st
  }

  /** Source slot `s`'s done stream. */
  done(s: number): Stream {
    let st = this.#done.get(s)
    if (st === undefined) {
      st = this.#client.stream(hid(this.h, s))
      this.#done.set(s, st)
    }
    return st
  }

  /** A new life: each kept stream starts again under its own id. */
  newLife(): void {
    for (const st of this.#kept.values()) st.newLife(st.id)
    for (const st of this.#done.values()) st.newLife(st.id)
  }
}

/** What a life gives its issuer. */
export interface IssuerOpts {
  /** The client's step object, whose streams the marks go on. */
  client: Client
  /** The target, as the step object holds it. */
  target: Resource
  /** The reader name: its home slot, and the printed line. */
  name: string
  streams: OutStreams
  /** Ends the life with an error: a marked write's or a done mark's failure (`derive-loop.9`). */
  end: (e: unknown) => void
  /** Hears of each done mark taken: its source slot and the record it names. */
  marked?: (s: number, d: number) => void
  /** Takes the one line a refusal nobody awaited prints (`derive-loop.3`); stderr by default. */
  say?: (line: string) => void
}

/** The record `fn` runs, while its hook takes writes. */
interface Rec {
  readonly s: number
  readonly q: number
  active: boolean
  /** Per output slot, its writes so far. */
  readonly count: Map<number, number>
}

/** What the issuer keeps of one source slot this life ran a record of. */
interface Src {
  readonly s: number
  /** The first record this life ran of it: a done mark names no record before it. */
  readonly first: number
  /** The last record this life ran of it. */
  ran: number
  /** Per record run or running, its writes not yet answered. */
  readonly open: Map<number, number>
  /** The record its last done mark in this life named, and whether that mark is still unanswered. */
  done: number
  marking: boolean
}

/** The issuer of one life (2.1). */
export class Issuer {
  readonly #client: Client
  readonly #target: Resource
  readonly #name: string
  readonly #home: number
  readonly #streams: OutStreams
  readonly #end: (e: unknown) => void
  readonly #marked: (s: number, d: number) => void
  readonly #say: (line: string) => void
  readonly #srcs = new Map<number, Src>()
  /** The newest record queued per source slot, for `derive-loop.5`'s off form. */
  readonly #queued = new Map<number, number>()
  /** The writes not yet answered, against the limit an app's client has, and the loop while it waits for room there. */
  readonly #line = new Queue()
  #roomy: (() => void) | null = null
  /** The source slots whose done mark may be due, the one owed longest first. */
  readonly #owed = new Set<Src>()
  /** Records run since the last done mark. */
  #since = 0
  /** Whether the reader was caught up when the last record ran. */
  #caughtUp = false
  /** Whether a pass over the owed slots is on its way. */
  #passing = false
  #rec: Rec | null = null
  /** The error the life ended with, once it has. */
  #stopped: { e: unknown } | null = null
  /** Whether a write of this life failed off its row, which ended the life's open writes. */
  #holed = false
  /** What this life sent (5.6's counted pins). */
  readonly counts = { writes: 0, dones: 0 }

  constructor(o: IssuerOpts) {
    if (o.streams.live !== null && !o.streams.live.stopped) throw new Error('fero: a deriver\'s life starts only once the one before has stopped')
    this.#client = o.client
    this.#target = o.target
    this.#name = o.name
    this.#home = homeSlot(o.name)
    this.#streams = o.streams
    this.#end = o.end
    this.#marked = o.marked ?? (() => undefined)
    this.#say = o.say ?? ((line) => { console.error(line) })
    o.streams.newLife()
    o.streams.live = this
  }

  /** Whether the life has ended. */
  get stopped(): boolean { return this.#stopped !== null }

  /** The newest record of source slot `s` the reader has queued. */
  queued(s: number, q: number): void {
    if (q > (this.#queued.get(s) ?? 0)) this.#queued.set(s, q)
  }

  /**
   * Record `q` of source slot `s` starts: the hook `e` carries while `fn(e)` runs (2.1). It takes
   * the writes `fn` makes on the target with `{ from: e }` until `end()`.
   */
  begin(s: number, q: number): (w: Issued) => unknown {
    if (!(Number.isSafeInteger(q) && q > 0)) throw new RangeError(`fero: a source sequence from 1, not ${q}`)
    sid(this.#streams.h, s)
    if (this.#rec !== null) this.#rec.active = false
    const rec: Rec = { s, q, active: true, count: new Map() }
    this.#rec = rec
    this.#srcOf(s, q)
    return (w) => this.#take(rec, w)
  }

  /** What is kept of source slot `s`, made when its first record, `q`, starts. */
  #srcOf(s: number, q: number): Src {
    let src = this.#srcs.get(s)
    if (src === undefined) this.#srcs.set(s, src = { s, first: q, ran: 0, open: new Map(), done: 0, marking: false })
    return src
  }

  /** The running record's `fn` has settled: its hook takes nothing more. */
  end(): void {
    if (this.#rec !== null) this.#rec.active = false
  }

  /** A write `fn` made with `{ from: e }`, checked and encoded where it was made. */
  #take(rec: Rec, w: Issued): unknown {
    const name = w.resource
    if (!rec.active || this.#stopped !== null) {
      return refused('bad-arg', name, { key: w.key.text, detail: 'a from: e after its record\'s fn settled', hint: 'Write with from: e only while fn(e) runs, and await nothing after it ends.' })
    }
    if (name !== this.#target.name) {
      return refused('bad-arg', name, { key: w.key.text, detail: `a from: e on ${name}, where the deriver writes ${this.#target.name}`, hint: 'Write with from: e only to the deriver\'s target.' })
    }
    const o = slotOfStep(w.key.rows[0] as Step)
    const n = rec.count.get(o) ?? 0
    // Off, no cap: the 257th write runs into the next record's numbers.
    if (rule('srchi-marks.10', () => n >= WRITES_MAX, false)) {
      return refused('too-many-outputs', name, { key: w.key.text, detail: `a record's write ${n + 1} to one output slot`, hint: 'Make at most 256 writes to one output slot from one record.' })
    }
    rec.count.set(o, n + 1)
    const q = BigInt(rec.q)
    // Off, no write number: every write of a record to one slot takes the same number.
    const number = rule('srchi-marks.9', () => q * 256n + BigInt(n), q * 256n)
    const handle = new Handle<Ack>(name)
    // A refusal on the row that nobody awaits is one line (`derive-loop.3`), in the deriver's own
    // words; a failure that ends the life is the life's to say. Off, nothing is printed.
    handle.whenLeft((err) => {
      if (this.#stopped === null && err instanceof FeroError && onRow(err)) rule('derive-loop.3', () => { this.#say(refusedLine(this.#name, err)) })
    })
    this.#send(rec, w, number, handle)
    return handle
  }

  /** Issues one marked write on its source slot's stream, with its number. */
  #send(rec: Rec, w: Issued, number: bigint, handle: Handle<Ack>): void {
    let h: Handle<Ack> | FeroError
    try {
      h = this.#client.writeGiven(this.#target, w, { stream: this.#streams.get(rec.s), number })
    } catch (err) {
      handle.end(false, err)
      this.#fail(err)
      return
    }
    if (h instanceof FeroError) {
      this.#refused(handle, h)
      return
    }
    this.counts.writes++
    const src = this.#srcOf(rec.s, rec.q)
    const bytes = w.body.bytes.length
    src.open.set(rec.q, (src.open.get(rec.q) ?? 0) + 1)
    this.#line.add(bytes)
    const over = (): void => {
      const left = (src.open.get(rec.q) as number) - 1
      if (left === 0) src.open.delete(rec.q)
      else src.open.set(rec.q, left)
      this.#line.drop(bytes)
      if (this.#roomy !== null && !this.#line.past(0)) {
        this.#roomy()
        this.#roomy = null
      }
      this.#owe(src)
    }
    h.then(
      (ack) => { over(); handle.end(true, ack) },
      (err: unknown) => { over(); this.#refused(handle, err) },
    )
  }

  /**
   * A marked write's failure (2.6). A refusal on the row is final and raised the mark: its handle
   * rejects, and no more. Any other failure ends the life, the client's own `timeout` and `closed`
   * too, whose numbers are holes.
   */
  #refused(handle: Handle<Ack>, err: unknown): void {
    handle.end(false, err)
    if (err instanceof FeroError && onRow(err)) return
    // A write that left no record holds back each later one of its slot, which would meet `gap` for
    // ever (`stream-numbers.2`). So every open write ends here, after a stop too, but not once a
    // later life has the streams.
    if (!this.#holed && this.#streams.live === this) {
      this.#holed = true
      this.#streams.newLife()
    }
    this.#fail(err)
  }

  /** Record `q` of source slot `s` has run: `fn` settled. Its done mark, or an older one, may be due (2.5). */
  ran(s: number, q: number, caughtUp: boolean): void {
    const src = this.#srcOf(s, q)
    src.ran = q
    this.#caughtUp = caughtUp
    this.#since++
    this.#owe(src)
  }

  /**
   * Null while the loop may run another record, else a wait until it may: so many writes wait for
   * their answers that one more would be refused `backpressure` to an app (`srchi-marks.13`). The
   * loop alone waits here, and its wait ends with the life.
   */
  room(): Promise<void> | null {
    // Off, the loop never waits.
    if (!rule('srchi-marks.13', () => this.#line.past(0), false)) return null
    return new Promise<void>((ok) => { this.#roomy = ok })
  }

  /**
   * A record of `src` ran, or a write or a done mark of it was answered, so its done mark may be
   * due. The pass runs once the turn's other answers are in: a batch of them makes one mark.
   */
  #owe(src: Src): void {
    if (this.#stopped !== null) return
    this.#owed.add(src)
    if (this.#passing || !(this.#caughtUp || this.#since >= DONE_EVERY)) return
    this.#passing = true
    void Promise.resolve().then(() => {
      this.#passing = false
      this.#pass()
    })
  }

  /**
   * Sends the done marks due (2.5): caught up, every owed slot's; behind, one in `DONE_EVERY`
   * records, for the slot owed longest. A slot with none due yet is owed again by its next record
   * or answer.
   */
  #pass(): void {
    for (const src of this.#owed) {
      if (this.#stopped !== null) return
      this.#owed.delete(src)
      if (this.#mark(src) && !this.#caughtUp) break
    }
  }

  /**
   * `src`'s done mark, if due: `d × 256 + 255` on its done stream at the home slot, `d` the last
   * record it ran below every record of it with a write unanswered. One is out at a time. Gives
   * whether one went.
   */
  #mark(src: Src): boolean {
    if (src.marking) return false
    // Off, it names the newest record queued, which fn may not have run.
    let d = rule('derive-loop.5', () => src.ran, Math.max(src.ran, this.#queued.get(src.s) ?? 0))
    // The lowest record with a write open is the first of `open`, since records run in order.
    // Off, the mark waits for no answer.
    const low = rule('srchi-marks.11', () => src.open.keys().next().value, undefined)
    if (low !== undefined && low - 1 < d) d = low - 1
    if (d < src.first || d <= src.done) return false
    let h: Handle<Ack> | FeroError
    try {
      h = this.#client.mark(this.#target, this.#streams.done(src.s), this.#home, BigInt(d) * 256n + 255n)
    } catch (err) {
      this.#fail(err)
      return false
    }
    if (h instanceof FeroError) {
      this.#fail(h)
      return false
    }
    this.counts.dones++
    this.#since = 0
    src.done = d
    src.marking = true
    h.then(() => {
      src.marking = false
      this.#marked(src.s, d)
      this.#owe(src)
    }, (err: unknown) => { this.#fail(err) })
    return true
  }

  /** A failure that is not a refusal on the row: the life ends with it (`derive-loop.9`). */
  #fail(e: unknown): void {
    if (this.#stopped !== null) return
    this.stop(e)
    this.#end(e)
  }

  /**
   * The life ends (2.1): nothing more is issued. Writes already issued are the client's; the next
   * life's start on their stream ends them, or the first of them to fail off its row (`#refused`).
   */
  stop(e: unknown): void {
    if (this.#stopped !== null) return
    this.#stopped = { e }
    if (this.#rec !== null) this.#rec.active = false
  }
}

/**
 * Whether a refusal was logged on the row, so it raised the mark (2.6): a guard's `conflict` or
 * `absent-row`, or a shape check's `absent-path`, `bad-shape`, `bad-key` or `sparse-hole` (`shape-rule.1` to `.3`).
 * Every other refusal, a server's or the client's own, may leave the number a hole.
 */
const ON_ROW = new Set(['conflict', 'absent-row', 'absent-path', 'bad-shape', 'bad-key', 'sparse-hole'])
const onRow = (e: FeroError): boolean => e.outcome === 'refused' && ON_ROW.has(e.code)

/** The one line a refused marked write nobody awaited prints (`derive-loop.3`). */
const refusedLine = (name: string, e: FeroError): string =>
  `fero: derive ${clean(name, 80)}: a marked write to ${clean(e.resource, 80)}${e.key === undefined ? '' : ` at ${clean(e.key.join('/'), 120)}`} was refused ${e.code}, and nothing awaited it; the loop goes on`

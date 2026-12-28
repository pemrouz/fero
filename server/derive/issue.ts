// The deriver's issuer (server/derive/DESIGN.md 2.2, 2.3, 2.5, 2.6): one life's marked writes,
// joins and bare marks, issued through the client's step object, as the server page's pick 14 has
// own asks use the client's stream code.
//
// A reader name `name` has a name part `h`, the low 50 bits of FNV-1a 64 over its UTF-8. Each
// source slot `s` has one stream, `sid(h, s)`: bit 63, then `h`, then `s` in the low 12 bits,
// the same in every life and process, so its high mark at an output slot is the reader's mark
// there. It has a second (DESIGN 2.4), its done stream `hid(h, s)`, the same with bit 62 set,
// which holds only bare marks at the home slot: `d × 256 + 255` once the life has run record `d`
// of `s` and every write of each record of `s` it ran up to `d` is answered. A write `fn` makes
// for record `q` of slot `s` is numbered `q × 256 + w`, `w` its place among the record's writes
// to that output slot; the 257th is refused where issued.
//
// Before the first write from `s` to an output slot `o` the reader has not joined, the issuer
// writes the joined-slot row `j:{s}:{o}` to `#groups` and holds the write, and every later one
// from `s` to `o`, until the row is answered; then a bare mark for the record before goes, and
// the writes, in order. The loop awaits the running record's joins before the next record.
//
// A bare mark (`q × 256 + 255`) goes to a joined slot a record left idle, so the slot does not
// hold the restart point back: only for a record `fn` has run, only to a slot with no write of
// the slot's stream waiting, and when the reader is caught up or 64 records have run there.
//
// Done marks go at the same passes, caught up or once the record done is 64 past the slot's last
// done mark this life sent (0 at its start), each naming the latest record of its slot that is
// done, so a restart passes it (V5-53).
//
// Writes are not awaited by the loop. A refusal on the row, `conflict`, `absent-row` or a shape
// check's `bad-shape`, is final and raises the mark: its handle rejects, and if nobody awaited
// it, it prints one line. Any other failure ends the life, so the record runs again from the
// marks and no output is lost.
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
import { SLOTS, slotOfStep } from '../../client/src/codec/slot.ts'
import { type Step } from '../../client/src/codec/change.ts'

/** How many marked writes one record may make to one output slot (`srchi-marks.10`). */
export const WRITES_MAX = 256

/** How many records of a source slot run between bare marks to an idle slot while behind (a dial). */
export const BARE_EVERY = 64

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

/** The partition of a reader's rows in `#groups`: the target, a slash, the name part in hex (2.3; pick 3 of 6.1). */
export const partitionOf = (target: string, h: bigint): string => `${target}/${h.toString(16)}`

/** A joined-slot row's key in its partition. */
export const joinRow = (s: number, o: number): string => `j:${s}:${o}`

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
  /** The client's step object, whose session writes the joins and whose streams the marks go on. */
  client: Client
  /** The target, as the step object holds it. */
  target: Resource
  /** `#groups`, as the step object holds it. */
  groups: Resource
  /** The reader name, for the printed line. */
  name: string
  streams: OutStreams
  /** The joined set `J` the life read (2.3): pairs of a source slot and an output slot. */
  joined: Iterable<readonly [number, number]>
  /** The home slot, joined for every source slot (`joined-slots.2`); null only with that rule switched off. */
  home: number | null
  /** Ends the life with an error: a marked write's, a join's or a bare mark's failure (`derive-loop.9`). */
  end: (e: unknown) => void
  /** Takes the one line a refusal nobody awaited prints (`derive-loop.3`); stderr by default. */
  say?: (line: string) => void
}

/** A write the hook took, with its number and the handle `fn` got. */
interface Entry { readonly w: Issued, readonly number: bigint, readonly handle: Handle<Ack> }

/** Per source slot and output slot: what the issuer keeps. */
interface Out {
  readonly s: number
  readonly o: number
  /** Whether `(s, o)` is in `J`. */
  joined: boolean
  /** The writes waiting behind its join, while a join is out. */
  waiting: Entry[] | null
  /** The last number given here in this life, a write's or a bare mark's; 0 for none. */
  last: bigint
  /** Writes issued here and not yet answered. */
  open: number
  /** The last record that wrote here in this life, or 0. */
  wrote: number
  /** Records of `s` run since its last write or bare mark. */
  since: number
}

/** The record `fn` runs, while its hook takes writes. */
interface Rec {
  readonly s: number
  readonly q: number
  active: boolean
  /** Per output slot, its writes so far. */
  readonly count: Map<number, number>
  /** Its joins, answered or not. */
  readonly joins: Promise<void>[]
}

/** The issuer of one life (2.1 steps 7 and 8). */
export class Issuer {
  readonly #client: Client
  readonly #target: Resource
  readonly #groups: Resource
  readonly #name: string
  readonly #streams: OutStreams
  readonly #home: number | null
  readonly #end: (e: unknown) => void
  readonly #say: (line: string) => void
  readonly #partition: string
  /** Per source slot, per output slot. */
  readonly #outs = new Map<number, Map<number, Out>>()
  /** Per source slot, the newest record queued, for `derive-loop.5`'s off form. */
  readonly #queued = new Map<number, number>()
  /** Per source slot, the last record this life ran of it: what a caught-up pass names there. */
  readonly #ran = new Map<number, number>()
  /** The source slots run since their last caught-up pass: the next caught-up pass covers them. */
  readonly #behind = new Set<number>()
  /** Per source slot, per record run or running, its writes issued and not yet answered. */
  readonly #open = new Map<number, Map<number, number>>()
  /** All of them, against the limit an app's client has, and the loop while it waits for room there. */
  readonly #line = new Queue()
  #roomy: (() => void) | null = null
  /** Per source slot, the record its last done mark in this life named. */
  readonly #done = new Map<number, number>()
  /** Per source slot, the first record this life ran of it: a done mark names no record before it. */
  readonly #first = new Map<number, number>()
  /** The source slots whose done mark may be due: a record ran there, or a write of it was answered. */
  readonly #owed = new Set<number>()
  /** Whether the reader was caught up when the last record ran: an out gone idle then gets its bare mark. */
  #caughtUp = false
  #rec: Rec | null = null
  /** The error the life ended with, once it has. */
  #stopped: { e: unknown } | null = null
  /** Whether a write of this life failed off its row, which ended the life's open writes. */
  #holed = false
  /** Who waits on the running record's joins: told when the life ends, and dropped after each wait. */
  readonly #waiting = new Set<(e: unknown) => void>()
  /** What this life sent: joins, bare marks and marked writes issued (5.6's counted pins). */
  readonly counts = { joins: 0, bares: 0, writes: 0, dones: 0 }

  constructor(o: IssuerOpts) {
    if (o.streams.live !== null && !o.streams.live.stopped) throw new Error('fero: a deriver\'s life starts only once the one before has stopped')
    this.#client = o.client
    this.#target = o.target
    this.#groups = o.groups
    this.#name = o.name
    this.#streams = o.streams
    this.#home = o.home
    this.#end = o.end
    this.#say = o.say ?? ((line) => { console.error(line) })
    this.#partition = partitionOf(o.target.name, o.streams.h)
    for (const [s, slot] of o.joined) this.#out(s, slot).joined = true
    o.streams.newLife()
    o.streams.live = this
  }

  /** Whether the life has ended. */
  get stopped(): boolean { return this.#stopped !== null }

  /** `(s, o)`'s state, made at its first use; home is joined for every source slot. */
  #out(s: number, o: number): Out {
    let outs = this.#outs.get(s)
    if (outs === undefined) {
      outs = new Map()
      this.#outs.set(s, outs)
    }
    let out = outs.get(o)
    if (out === undefined) {
      out = { s, o, joined: o === this.#home, waiting: null, last: 0n, open: 0, wrote: 0, since: 0 }
      outs.set(o, out)
    }
    return out
  }

  /** Whether `(s, o)` is in the life's joined set now. */
  joined(s: number, o: number): boolean { return this.#outs.get(s)?.get(o)?.joined === true || o === this.#home }

  /** The newest record of source slot `s` the reader has queued. */
  queued(s: number, q: number): void {
    if (q > (this.#queued.get(s) ?? 0)) this.#queued.set(s, q)
  }

  /**
   * Record `q` of source slot `s` starts: the hook `e` carries while `fn(e)` runs (2.1 step 7).
   * It takes the writes `fn` makes on the target with `{ from: e }` until `end()`.
   */
  begin(s: number, q: number): (w: Issued) => unknown {
    if (!(Number.isSafeInteger(q) && q > 0)) throw new RangeError(`fero: a source sequence from 1, not ${q}`)
    sid(this.#streams.h, s)
    if (this.#rec !== null) this.#rec.active = false
    const rec: Rec = { s, q, active: true, count: new Map(), joins: [] }
    this.#rec = rec
    return (w) => this.#take(rec, w)
  }

  /** The running record's `fn` has settled: its hook takes nothing more. */
  end(): void {
    if (this.#rec !== null) this.#rec.active = false
  }

  /**
   * Resolves once every join the running record needs is answered; rejects if the life ends
   * first. It leaves no waiter behind once it settles, so a life that runs for ever holds
   * nothing a record.
   */
  settled(): Promise<void> {
    const joins = this.#rec?.joins ?? []
    if (this.#stopped !== null) return Promise.reject(this.#stopped.e)
    return new Promise<void>((ok, err) => {
      const stopped = (e: unknown): void => { err(e) }
      this.#waiting.add(stopped)
      Promise.all(joins).then(() => {
        this.#waiting.delete(stopped)
        if (this.#stopped !== null) err(this.#stopped.e)
        else ok()
      }, (e: unknown) => {
        this.#waiting.delete(stopped)
        err(e)
      })
    })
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
    const e: Entry = { w, number, handle: new Handle<Ack>(name) }
    const out = this.#out(rec.s, o)
    out.wrote = rec.q
    if (!out.joined && out.waiting === null) this.#join(rec, out)
    if (out.joined) this.#send(out, e)
    else (out.waiting as Entry[]).push(e)
    return e.handle
  }

  /** Writes `(s, o)`'s joined-slot row, and holds the slot's writes until it is answered (`joined-slots.1`). */
  #join(rec: Rec, out: Out): void {
    out.waiting = []
    this.counts.joins++
    const h = this.#client.write(this.#groups, [this.#partition, joinRow(out.s, out.o)], 'update', { s: out.s, o: out.o }, undefined)
    // Off, the join is sent and not awaited: the writes go at once.
    const awaited = rule('joined-slots.1', () => true, false)
    if (!awaited) this.#joined(rec.q, out)
    const answered = (h instanceof FeroError ? Promise.reject(h) : Promise.resolve(h as PromiseLike<unknown>)).then(
      () => { if (awaited) this.#joined(rec.q, out) },
      (e: unknown) => { this.#fail(e) },
    )
    if (awaited) rec.joins.push(answered)
  }

  /** `(s, o)` joined: a bare mark for the record before `r`, then the writes that waited, in order. */
  #joined(r: number, out: Out): void {
    if (this.#stopped !== null) return
    const waiting = out.waiting ?? []
    out.waiting = null
    out.joined = true
    // Sequences start at 1, so record 0 is none: no bare mark names it. Off, no bare marks, this one too.
    if (r > 1) rule('derive-loop.4', () => { this.#bare(out, r - 1) })
    for (const e of waiting) this.#send(out, e)
  }

  /** Issues one marked write on its source slot's stream, with its number; once the life has ended, rejects it (pick 10). */
  #send(out: Out, e: Entry): void {
    if (this.#stopped !== null) {
      e.handle.end(false, this.#stopped.e)
      return
    }
    let h: Handle<Ack> | FeroError
    try {
      h = this.#client.writeGiven(this.#target, e.w, { stream: this.#streams.get(out.s), number: e.number })
    } catch (err) {
      e.handle.end(false, err)
      this.#fail(err)
      return
    }
    if (e.number > out.last) out.last = e.number
    if (h instanceof FeroError) {
      this.#answered(e, h)
      return
    }
    this.counts.writes++
    out.open++
    const q = Number(e.number >> 8n)
    const bytes = e.w.body.bytes.length
    this.#opened(out.s, q, 1)
    this.#line.add(bytes)
    const over = (): void => {
      out.open--
      this.#opened(out.s, q, -1)
      this.#line.drop(bytes)
      if (this.#roomy === null || this.#line.past(0)) return
      this.#roomy()
      this.#roomy = null
    }
    h.then(
      (ack) => { over(); e.handle.end(true, ack); this.#idle(out) },
      (err: unknown) => { over(); this.#answered(e, err); this.#idle(out) },
    )
  }

  /**
   * `(s, o)`'s last write was answered. If the reader was caught up at the last record run, no
   * record may come to pass again, so the pass for `s` runs now (a pass skips an out with a write
   * open, and once caught up nothing else would name it).
   */
  #idle(out: Out): void {
    if (this.#stopped !== null) return
    // A write answered may make the slot's done mark due: caught up, it goes now.
    this.#owed.add(out.s)
    if (this.#caughtUp) this.#dones(out.s, true)
    if (out.open > 0) return
    const q = this.#ran.get(out.s)
    if (q === undefined) return
    // Behind, the next caught-up pass covers its slot.
    if (!this.#caughtUp) {
      this.#behind.add(out.s)
      return
    }
    // Off, no bare marks.
    rule('derive-loop.4', () => { this.#pass(out.s, q, true) })
  }

  /**
   * A marked write's failure (2.6). A refusal on the row is final and raised the mark: its handle
   * rejects, and if nobody awaited it, one line (`derive-loop.3`). Any other failure ends the life,
   * the client's own `timeout` and `destroyed` too, whose numbers are holes (pick 8).
   */
  #answered(e: Entry, err: unknown): void {
    e.handle.end(false, err)
    if (err instanceof FeroError && onRow(err)) {
      // Off, nothing is printed.
      if (this.#stopped === null && !e.handle.awaited) rule('derive-loop.3', () => { this.#say(refusedLine(this.#name, err)) })
      return
    }
    // The write's number may be a hole, which the client's later writes pass over: one that landed
    // would raise the mark over it, and the write, made again, would read as a repeat. So every
    // open write ends here, after a stop too, but not once a later life has the streams.
    if (!this.#holed && this.#streams.live === this) {
      this.#holed = true
      this.#streams.newLife()
    }
    this.#fail(err)
  }

  /**
   * Record `q` of source slot `s` has run: `fn` settled and its joins were answered. A pass then
   * sends the bare marks it is due (2.5; pick 9 of 6.1): for `s`, and once the reader is caught
   * up, for every source slot this life ran a record of, each at the last record it ran (2.5 says
   * per `(s, o)`, so a slot whose last record ran while behind is marked too; and an out whose
   * write was open at the pass is passed again at its answer, by `#idle`).
   */
  ran(s: number, q: number, caughtUp: boolean): void {
    if (this.#stopped !== null) return
    if (this.#home !== null) this.#out(s, this.#home)
    for (const out of this.#outs.get(s)?.values() ?? []) {
      if (out.wrote === q) out.since = 0
      else out.since++
    }
    this.#ran.set(s, q)
    this.#caughtUp = caughtUp
    // Off, no bare marks.
    rule('derive-loop.4', () => {
      this.#pass(s, q, caughtUp)
      if (!caughtUp) {
        this.#behind.add(s)
        return
      }
      // A slot passed caught up needs no pass again until it runs a record or an output goes idle.
      this.#behind.delete(s)
      for (const t of this.#behind) this.#pass(t, this.#ran.get(t) as number, true)
      this.#behind.clear()
    })
    if (!this.#first.has(s)) this.#first.set(s, q)
    this.#owed.add(s)
    this.#dones(s, caughtUp)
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

  /** Counts a write of record `q` of source slot `s` issued (`by` 1) or answered (-1). */
  #opened(s: number, q: number, by: number): void {
    let recs = this.#open.get(s)
    if (recs === undefined) this.#open.set(s, recs = new Map())
    const n = (recs.get(q) ?? 0) + by
    if (n === 0) recs.delete(q)
    else recs.set(q, n)
  }

  /**
   * The done marks due: caught up, each owed slot's; behind, slot `s`'s once 64 records have run
   * since its last.
   */
  #dones(s: number, caughtUp: boolean): void {
    if (!caughtUp) {
      this.#done1(s, false)
      return
    }
    for (const t of this.#owed) this.#done1(t, true)
    this.#owed.clear()
  }

  /**
   * Source slot `s`'s done mark, if due: `d × 256 + 255` on its done stream at the home slot, `d`
   * the last record it ran below every record of it with a write unanswered, and one this life ran.
   */
  #done1(s: number, caughtUp: boolean): void {
    if (this.#stopped !== null || this.#home === null) return
    const ran = this.#ran.get(s)
    if (ran === undefined) return
    let d = ran
    // Off, a done mark names the last record run, its writes answered or not.
    if (rule('derive-loop.1', () => true, false)) {
      for (const [q, n] of this.#open.get(s) ?? []) if (n > 0 && q - 1 < d) d = q - 1
    }
    const last = this.#done.get(s) ?? 0
    if (d < (this.#first.get(s) as number) || d <= last || (!caughtUp && d - last < BARE_EVERY)) return
    this.#done.set(s, d)
    let h: Handle<Ack> | FeroError
    try {
      h = this.#client.mark(this.#target, this.#streams.done(s), this.#home, BigInt(d) * 256n + 255n)
    } catch (err) {
      this.#fail(err)
      return
    }
    if (h instanceof FeroError) {
      this.#fail(h)
      return
    }
    this.counts.dones++
    h.then(() => undefined, (err: unknown) => { this.#fail(err) })
  }

  /** The bare marks due for source slot `s` after record `q`. */
  #pass(s: number, q: number, caughtUp: boolean): void {
    for (const out of this.#outs.get(s)?.values() ?? []) {
      if (!out.joined || out.wrote === q || out.open > 0 || out.waiting !== null) continue
      // Off, it names the newest record queued, which fn may not have run.
      const named = rule('derive-loop.5', () => q, Math.max(q, this.#queued.get(s) ?? q))
      if (BigInt(named) * 256n + 255n <= out.last) continue
      if (!caughtUp && out.since < BARE_EVERY) continue
      this.#bare(out, named)
    }
  }

  /** A bare mark for record `q` at `(s, o)`: `q × 256 + 255` on the source slot's stream. */
  #bare(out: Out, q: number): void {
    const n = BigInt(q) * 256n + 255n
    let h: Handle<Ack> | FeroError
    try {
      h = this.#client.mark(this.#target, this.#streams.get(out.s), out.o, n)
    } catch (err) {
      this.#fail(err)
      return
    }
    out.last = n
    out.since = 0
    if (h instanceof FeroError) {
      this.#fail(h)
      return
    }
    this.counts.bares++
    h.then(() => undefined, (err: unknown) => { this.#fail(err) })
  }

  /** A failure that is not a refusal on the row: the life ends with it (`derive-loop.9`). */
  #fail(e: unknown): void {
    if (this.#stopped !== null) return
    this.stop(e)
    this.#end(e)
  }

  /**
   * The life ends (2.1 step 9): each write waiting behind a join rejects with `e`, and nothing
   * more is issued. Writes already issued are the client's; the next life's start on their
   * stream ends them, or the first of them to fail off its row (`#answered`).
   */
  stop(e: unknown): void {
    if (this.#stopped !== null) return
    this.#stopped = { e }
    if (this.#rec !== null) this.#rec.active = false
    for (const outs of this.#outs.values()) {
      for (const out of outs.values()) {
        const waiting = out.waiting ?? []
        out.waiting = null
        for (const w of waiting) w.handle.end(false, e)
      }
    }
    for (const w of this.#waiting) w(e)
    this.#waiting.clear()
  }
}

/**
 * Whether a refusal was logged on the row, so it raised the mark: `conflict`, `absent-row` or, since
 * V5-50, a shape check's `bad-shape` (`shape-rule.3`), and since V5-59 `shape-rule.2`'s `bad-key`,
 * `bad-shape` and `sparse-hole`: the five the kernel logs for a marked write on every copy, which
 * the client never leaves out as a hole (2.6; pick 8 of 6.1, amended). Every other refusal, a
 * server's or the client's own, may leave the number a hole.
 */
const ON_ROW = new Set(['conflict', 'absent-row', 'bad-shape', 'bad-key', 'sparse-hole'])
const onRow = (e: FeroError): boolean => e.outcome === 'refused' && ON_ROW.has(e.code)

/** The one line a refused marked write nobody awaited prints (`derive-loop.3`). */
const refusedLine = (name: string, e: FeroError): string =>
  `fero: derive ${clean(name, 80)}: a marked write to ${clean(e.resource, 80)}${e.key === undefined ? '' : ` at ${clean(e.key.join('/'), 120)}`} was refused ${e.code}, and nothing awaited it; the loop goes on`

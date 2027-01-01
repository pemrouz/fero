// Every read of the log in a client (client DESIGN 2.30, 2.31): the options and positions of
// `changes(opts)` and `past(pos, opts)` read at the call (`changes.1`), each read opened and kept
// until it is over, the writes one holds (V5-104) and the credit each frees.
import { putCredit } from './codec/flow.ts'
import { slotOfText } from './codec/slot.ts'
import { type LogPlan, type Pos as Parsed, type Positions, cursorOfOther, logReadOf, posOf } from './positions.ts'
import { Reader } from './changes.ts'
import { type Past, PastRead } from './past.ts'
import { aborted, endsOf } from './get.ts'
import { durationOf } from './duration.ts'
import { FeroError, refused } from './error.ts'
import { type LogPart, type LogRead } from './log.ts'
import { type Net } from './net.ts'
import { type Resource } from './opens.ts'
import { type Sub, type Subs } from './subs.ts'
import { sizeOf } from './opening.ts'
import { signalOf, untilOf } from './ends.ts'
import { isPlainObject, optionsOf } from './lens.ts'
import type { Changes, Entry } from './types.ts'

// ---- Its options ----

const ARGS = 'changes() takes from, to, credit, signal and until.'
const PAST_ARGS = 'past() takes a position, and to, signal and timeout: past(-3, { to: \'latest\' }).'

/** A reader's window in bytes: `credit`, a Size; 1 MiB unset, 64 KiB to 64 MiB. */
export const creditOf = (resource: string, v: unknown): number | FeroError => {
  if (v === undefined) return 2 ** 20
  const n = sizeOf(v)
  if (n !== null && n >= 2 ** 16 && n <= 2 ** 26) return n
  return refused('bad-arg', resource, { detail: `a credit of ${typeof v === 'string' ? JSON.stringify(v.slice(0, 32)) : typeof v}`, hint: 'Give credit as a size from 64KB to 64MB, such as \'1MB\': 1KB is 1,024 bytes.' })
}

/** A position as `posOf` reads it. */
type Read = ReturnType<typeof posOf>

/** The checks of a start and an end once read: a cursor of another resource, of another row, or a row's on the root, is `bad-cursor`. */
const planOf = (res: Resource, rows: string[], from: Parsed | FeroError, to: Parsed | FeroError | null): LogPlan | FeroError => {
  if (from instanceof FeroError) return from
  if (to instanceof FeroError) return to
  for (const p of [from, to]) {
    const other = p === null ? null : cursorOfOther(p, res)
    if (other !== null) return other
    if (p?.kind !== 'cursor' || !('slot' in p.cursor.place)) continue
    // A row's cursor says nothing of the other rows.
    if (rows.length === 0) return refused('bad-cursor', res.name, { detail: 'a row\'s cursor on the root', hint: 'Pass a cursor the whole resource gave, c.cursor of a connect() or a changes() on it: a row\'s names that row alone.' })
    if (p.cursor.place.slot !== slotOfText(rows[0] as string)) return refused('bad-cursor', res.name, { detail: 'a cursor that names no place of the row', hint: 'Pass a cursor this lens gave: it names no place of this row.' })
  }
  return logReadOf(placed(from, res, rows), to === null ? null : placed(to, res, rows), res.name)
}

/** The version of a row before any write, as a remove of nothing is told: no commit holds it, so it is the place before them all. */
const placed = (p: Parsed, res: Resource, rows: string[]): Parsed =>
  p.kind === 'version' && p.version.seq === 0 ? { kind: 'cursor', cursor: { resource: res.id, incarnation: res.incarnation, place: { slot: slotOfText(rows[0] as string), at: p.version } } } : p

// ---- Every reader of a client ----

export class Logs {
  readonly net: Net
  readonly subs: Subs
  readonly #all = new Set<LogRead>()
  /** Readers made: each one's number. */
  made = 0

  /** The positions this client has seen of a resource. */
  readonly seen: (res: Resource) => Positions

  constructor(net: Net, subs: Subs, seen: (res: Resource) => Positions) {
    this.net = net
    this.subs = subs
    this.seen = seen
  }

  /**
   * `changes(opts)` on `rows` (none: the root) at `path`, its checks made at the call: a refusal
   * throws there, but one of a promise's cursor, which the loop's first `next()` and `closed` give.
   */
  open(res: Resource, rows: string[], path: string[], opts: unknown): Changes<Entry> {
    const name = res.name
    if (opts !== undefined && !isPlainObject(opts)) throw refused('bad-arg', name, { detail: 'changes() options that are no plain object', hint: ARGS })
    const o = opts === undefined ? {} : optionsOf(opts, ['from', 'to', 'credit', 'signal', 'until'])
    if (typeof o === 'string') throw refused('bad-arg', name, { detail: `changes() option ${o}`, hint: ARGS })
    const credit = creditOf(name, o.credit)
    if (credit instanceof FeroError) throw credit
    const signal = o.signal === undefined ? null : signalOf(name, o.signal)
    if (signal instanceof FeroError) throw signal
    const until = o.until === undefined ? null : untilOf(name, 'changes()', o.until)
    if (until instanceof FeroError) throw until
    const root = rows.length === 0
    const from = posOf(o.from === undefined ? 'latest' : o.from, root, name, 'from')
    const to = o.to === undefined ? null : posOf(o.to, root, name, 'to')
    const r = new Reader(this, res, rows, path, credit)
    this.#begin(r, from, to)
    r.listen(signal, until)
    return r
  }

  /**
   * `past(pos, opts)` on the row or room `rows` at `path` (past.ts): a promise of what was there,
   * which each refusal rejects.
   */
  async past(res: Resource, rows: string[], path: string[], pos: unknown, opts: unknown): Promise<Past> {
    const name = res.name, bad = (detail: string, hint = PAST_ARGS): FeroError => refused('bad-arg', name, { detail, hint })
    if (rows.length === 0) throw bad('past() of every row', 'Call past() on a row or a room; read what every row did from a time with changes({ from: new Date(...) }).')
    if (opts !== undefined && !isPlainObject(opts)) throw bad('past() options that are no plain object')
    const o = opts === undefined ? {} : optionsOf(opts, ['to', 'signal', 'timeout'])
    if (typeof o === 'string') throw bad(`past() option ${o}`)
    const signal = o.signal === undefined ? null : signalOf(name, o.signal)
    if (signal instanceof FeroError) throw signal
    const timeout = o.timeout === undefined ? null : durationOf(name, o.timeout, 'timeout')
    if (timeout instanceof FeroError) throw timeout
    const key = [...rows, ...path]
    if (signal?.aborted === true) throw aborted(name, key, 'past()', null)
    const from = posOf(pos, false, name, 'past()')
    const to = o.to === undefined ? null : posOf(o.to, false, name, 'to')
    return new Promise<Past>((ok, err) => {
      const r: PastRead = new PastRead(this, res, rows, path, endsOf(name, this.net.after, { signal, timeout }, key, 'past()', () => { r.drop() }, ok, err))
      try { this.#begin(r, from, to) } catch (e) { r.fail(e) }
    })
  }

  /** `r` begins once its start and its end are read: now, or when a promise of its start gives it, and the layout is known (`open.4`), which its cursor is read against. */
  #begin(r: LogRead, from: Read, to: Read | null): void {
    const { res, rows } = r
    if (res.routes === null || from instanceof Promise || to instanceof Promise) {
      void Promise.all([from, to, res.known]).then(([f, t]) => {
        const plan = planOf(res, rows, f, t)
        if (plan instanceof FeroError) r.fail(plan)
        else r.begin(plan)
      }, (e: unknown) => { r.fail(e) })
    } else {
      const plan = planOf(res, rows, from, to)
      if (plan instanceof FeroError) throw plan
      r.begin(plan)
    }
    this.#all.add(r)
    this.net.pulse.beat()
  }

  remove(r: LogRead): void {
    if (this.#all.delete(r)) this.net.pulse.beat()
  }

  /** The `changes()` readers of `res` that are open, for `f.cluster`. */
  opened(res: Resource): Reader[] { return [...this.#all].filter((r): r is Reader => r instanceof Reader && r.res === res) }

  /**
   * What holds a write of `res` in `slot` made now (`changes.1`, V5-104): each reader of it whose
   * part in the slot's group starts or ends at now and is not open yet, until none is; null when none is.
   */
  holdOf(res: string, slot: number | null): (() => boolean) | null {
    let held: LogRead[] | null = null
    if (slot !== null) for (const r of this.#all) if (r.res.name === res && r.holds(slot)) (held ??= []).push(r)
    return held === null ? null : () => (held as LogRead[]).some((r) => r.holds(slot as number))
  }

  /** Whether a reader is open: it holds the process as a live link does. */
  get live(): boolean { return this.#all.size > 0 }

  /** Whether a free waits to go: a quarter of its window at least. */
  due(): boolean { return this.#owed().length > 0 }

  /** The drain's part: each sub's frees, a quarter of its window at least, put on its link. */
  send(): void {
    for (const p of this.#owed()) {
      const s = p.sub as Sub
      const n = p.owed
      p.owed = 0
      s.link?.message((w) => { putCredit(w, s.no, n) })
    }
  }

  /** The parts whose frees are a quarter of their window or more, their sub out on a link that is up. */
  #owed(): LogPart[] {
    const out: LogPart[] = []
    for (const r of this.#all) {
      for (const p of r.parts) {
        const s = p.sub
        if (s !== null && p.owed >= r.credit / 4 && s.on && s.link?.state === 'up') out.push(p)
      }
    }
    return out
  }

  /** The resource ended: each of its reads, or each past, ends as at a disconnect, or, with `why`, fails with it. */
  closed(res: Resource, why: FeroError | null, pasts: boolean): void {
    for (const r of [...this.#all]) if (r.res === res && (!pasts || r.past)) { if (why === null) r.end(); else r.fail(why) }
  }
}

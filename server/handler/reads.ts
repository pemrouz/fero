// What a handler's `get()` is answered from (server/DESIGN.md 2.9; spec/METHODS.md picks 6 to 9):
// this server's own copy of the resource, by call 6 (rows.ts), at once where the copy is known to
// hold all that the handler was told. A read waits
//
// - while the copy may be behind that (`positions.2`): until the row's own version says it is not,
//   looked at after each take that told of its group, or until a fresh point asked since is
//   reached, whichever is first;
// - for a fresh point alone, with `fresh: true`;
// - with `when`, until its test passes, called on each new version of the row.
//
// What the handler was told is the highest place its server has been told in the row's slot, a
// write's version or a refusal's current, by a run's hand-in or by the life's client, each place a
// nested call's answer says its run wrote (pick 20) among them; and that a nested call has ended whose
// answer does not say. A copy that leads may be behind too: it answers a write once two others hold it, and applies it once its
// own disk does.
import { rule } from '../../client/src/rule.ts'
import { type SlotAt } from '../../client/src/codec/cursor.ts'
import { slotOfText } from '../../client/src/codec/slot.ts'
import { type Parts, versionText } from '../../client/src/codec/version.ts'
import { type Step } from '../../client/src/codec/change.ts'
import { freeze } from '../../client/src/data.ts'
import { FeroError, refused } from '../../client/src/error.ts'
import { type GetOpts, NAMED, aborted, endsOf, getArgs, leafAt, namedStep, withVersion } from '../../client/src/get.ts'
import { keyToRead } from '../../client/src/key.ts'
import { TIMEOUT } from '../../client/src/codec/code.ts'
import { type Given } from './given.ts'
import { type Places, type Positions, atOrPast, past } from '../../client/src/positions.ts'
import { type Room, type Row, everyRow, placeOf, rowOf } from '../rows.ts'

/** A point not reached is asked again this long after, while a read waits for it (server/DESIGN.md 2.13). */
export const POINT_AGAIN_MS = 200

/** What a copy needs of the main thread. */
export interface Seams {
  readonly name: string
  readonly room: Room
  /** The highest places the life's client has seen here; null when it has seen none (`tell` is given the runs'). */
  readonly seen: () => Positions | null
  readonly groupOf: (slot: number) => number
  /** A fresh point of the resource (call 9). */
  readonly point: () => Promise<boolean>
  /** Runs `fire` at the first step `ms` from now, unless the drop it gives is called first. */
  readonly after: (ms: number, fire: () => void) => () => void
  /**
   * A replay's (spec/METHODS.md pick 13), which is told how each read of the run went and does not
   * find it out: whether its read `n` waited, and, once it does here, what looks at the copy for it.
   */
  readonly replay?: { waited(n: number): boolean, waits(n: number, look: () => void): void }
}

/** A run, as its reads know it. */
export interface Asker {
  /** How many of its nested calls have ended whose answers do not say where they wrote. */
  readonly called: () => number
  /** How many of those the copy is known to hold the writes of. */
  held: number
  /** How many reads it has made. */
  reads: number
  /** Where how a read that waited went is written down. */
  readonly given: Pick<Given, 'waits' | 'ended'>
}

/** What a read's wait ends with: a run's handler, or, for its `set(fn)`s, the run. */
export interface Life {
  /** Whether it has ended, so that no end of it will come. */
  readonly over: () => boolean
  /** What ends each read that waits, called at its end. */
  readonly waits: Set<() => void>
}

/** The places a read waits for, none. */
const NONE: readonly SlotAt[] = []

/** One read, from its call to its answer. */
interface Read {
  readonly run: Asker
  /** Which of its run's reads it is, from 1. */
  readonly n: number
  readonly life: Life
  /** The row's key; undefined for the root. */
  readonly row: string | undefined
  readonly path: readonly Step[]
  readonly opts: GetOpts
  /** The group whose takes it looks after, null for any; set once it waits. */
  group: number | null
  /** The places the copy must hold first, not known to hold them yet: one for a row. */
  places: readonly SlotAt[]
  /** Whether only a point's end answers it. */
  point: boolean
  /** `run.called()` as it was made. */
  readonly called: number
  /** The version `when` was last called on, null for no row; undefined before the first call. */
  tested: Parts | null | undefined
  value: unknown
  ok: (v: unknown) => void
  err: (e: unknown) => void
}

const unsettled = (): void => {}

/** This server's copy of one resource, as its handlers read it. */
export class Copy {
  readonly #main: Seams
  /** The place each slot is known to have here, by a row read or a point reached. */
  readonly #held: Places = new Map()
  /** The highest place a run was told in each slot, and its row, until the slot is known to have it. */
  readonly #ahead = new Map<number, { readonly at: Parts, readonly row: string }>()
  readonly #waiting = new Set<Read>()
  /** The groups told of since the last look. */
  readonly #told = new Set<number>()
  /** The reads that share the point asked in this turn, or null. */
  #asking: Set<Read> | null = null
  #closed = false

  constructor(main: Seams) { this.#main = main }

  /** `get()` at `steps`, or of every row on the root, for `run`, while `life` lasts: its options, its key and its answer as a client's `get()`'s. */
  get(run: Asker, life: Life, steps: readonly unknown[], args: readonly unknown[]): Promise<unknown> {
    const { name } = this.#main
    const opts = getArgs(name, args, steps.length === 0)
    if (opts instanceof FeroError) return Promise.reject(opts)
    // The copy holds no place in the log to give (spec/METHODS.md).
    if (opts.version && steps.length === 0) return Promise.reject(refused('bad-arg', name, { detail: 'get({ version: true }) of every row in a handler', hint: 'Call it on a row\'s lens: a handler reads every row with no version.' }))
    const key = keyToRead(name, steps)
    if (key instanceof FeroError) return Promise.reject(key)
    const named = [...key.rows, ...key.path]
    if (opts.signal?.aborted === true) return Promise.reject(aborted(name, named, opts.when !== null, null))
    const row = key.rows[0]
    const called = run.called()
    const n = ++run.reads
    const { replay } = this.#main
    const r: Read = { run, n, life, row, path: key.path, opts, group: null, places: NONE, point: opts.fresh, called, tested: undefined, value: undefined, ok: unsettled, err: unsettled }
    try {
      if (replay === undefined) this.#needs(r)
      else r.point = replay.waited(n)
      if (this.#look(r)) return Promise.resolve(r.value)
    } catch (e) {
      return Promise.reject(e)
    }
    return this.#wait(r, named)
  }

  /** A run's hand-in was answered with a place of `row`: its write's version, or a refusal's current. */
  tell(row: string, at: Parts): void {
    const slot = slotOfText(row)
    const had = this.#ahead.get(slot)
    if (had === undefined || past(at, had.at)) this.#ahead.set(slot, { at, row })
  }

  /** What the copy must hold before `r` is answered (`positions.2`). Off, nothing: it may be behind. */
  #needs(r: Read): void {
    r.places = rule('positions.2', () => this.#unheld(r.row), NONE)
    if (r.called > r.run.held && rule('positions.2', () => true, false)) r.point = true
  }

  /** The places told that the copy is not known to hold: the slot of `row`, or every slot. */
  #unheld(row: string | undefined): readonly SlotAt[] {
    const seen = this.#main.seen()
    if (row === undefined) return [...new Set([...seen?.behind(this.#held).map((x) => x[0]) ?? [], ...this.#ahead.keys()])].flatMap((slot) => this.#behind(slot, seen, row))
    return this.#behind(slotOfText(row), seen, row)
  }

  /** The place `slot` must have for a read of `row`, or none. */
  #behind(slot: number, seen: Positions | null, row: string | undefined): readonly SlotAt[] {
    const ahead = this.#ahead.get(slot)
    const mine = seen?.at(slot)
    const at = ahead === undefined || (mine !== undefined && past(mine, ahead.at)) ? mine : ahead.at
    if (at === undefined) return NONE
    const held = this.#held.get(slot)
    if (held !== undefined && atOrPast(held, at)) return NONE
    // A slot is applied in its order, so the row told of says it of every other row there, with no
    // point. The read's own row says it when it is looked at.
    if (at === ahead?.at && ahead.row !== row) {
      const has = placeOf(this.#main.room, ahead.row)
      if (has !== null && atOrPast(has, at)) {
        this.#holds([{ slot, at }])
        return NONE
      }
    }
    return [{ slot, at }]
  }

  /** The copy holds `places`: a later read there needs no more. */
  #holds(places: readonly SlotAt[]): void {
    for (const { slot, at } of places) {
      const had = this.#held.get(slot)
      if (had === undefined || past(at, had)) this.#held.set(slot, at)
      const ahead = this.#ahead.get(slot)
      if (ahead !== undefined && atOrPast(at, ahead.at)) this.#ahead.delete(slot)
    }
  }

  /** Reads what `r` names, and gives whether that was its answer, in `value`. Throws what the read, the path or `when` throws. */
  #look(r: Read): boolean {
    if (r.point) return false
    const { name, room } = this.#main
    const got: Row | null = r.row === undefined ? null : rowOf(room, r.row)
    const [need] = r.places
    if (need !== undefined) {
      // No one row's version says it of every row, so the root waits for the point.
      if (got === null || !atOrPast(got.at, need.at)) return false
      this.#holds(r.places)
      r.places = NONE
    }
    const { when } = r.opts
    if (when !== null && r.row !== undefined) {
      const last = r.tested
      if (last !== undefined && (got === null ? last === null : last !== null && last.seq === got.at.seq && last.epoch === got.at.epoch)) return false
      r.tested = got === null ? null : got.at
    }
    const v = r.row === undefined ? everyRow(room) : got === null ? undefined
      : r.opts.version ? withVersion(got.value, r.path, versionText(got.at.epoch, got.at.seq)) : leafAt(freeze(got.value), r.path)
    if (v === NAMED) throw namedStep(name, [r.row as string, ...r.path])
    r.value = v
    return when === null || Boolean(when(v))
  }

  /** `r`'s promise, once its first look gave no answer. */
  #wait(r: Read, named: readonly Step[]): Promise<unknown> {
    const { name, after } = this.#main
    const when = r.opts.when !== null
    const why = (): FeroError => refused('aborted', name, { key: named.map(String), detail: `${when ? 'get({ when })' : 'get()'} waited past its handler's end`, hint: 'Await the read before the handler returns.' })
    // Nothing will end a wait made after its run did.
    if (when && r.life.over()) return Promise.reject(why())
    if (this.#closed) return Promise.reject(closed(name, named))
    if (r.row !== undefined) r.group = this.#main.groupOf(slotOfText(r.row))
    r.run.given.waits(r.n)
    const p = new Promise<unknown>((ok, err) => {
      const over = (): void => {
        // No one may be left to read it, and a read nobody reads is no failure.
        p.catch(unsettled)
        r.err(why())
      }
      const off = (): void => {
        this.#waiting.delete(r)
        r.life.waits.delete(over)
      }
      const late = (ms: number, fire: () => void): (() => void) => after(ms, () => { r.run.given.ended(r.n, TIMEOUT); fire() })
      const ends = endsOf(name, late, r.opts, named, when, off, ok, err)
      r.ok = (v) => { off(); ends.ok(v) }
      r.err = (e) => { off(); ends.err(e) }
      this.#waiting.add(r)
      r.life.waits.add(over)
      if (this.#main.replay !== undefined) this.#main.replay.waits(r.n, () => { r.point = false; this.#again(r) })
      else if (r.point || r.places.length > 0) this.#ask(r)
    })
    return p
  }

  /** `r` waits for a point asked now. */
  #ask(r: Read): void {
    const asking = this.#asking
    if (asking !== null) {
      asking.add(r)
      return
    }
    const reads = this.#asking = new Set([r])
    // The reads of one turn share it: what they were told came before the turn, or with it.
    queueMicrotask(() => { this.#asking = null })
    void this.#main.point().then((reached) => { this.#ended(reads, reached) })
  }

  /** The point `reads` share ended. */
  #ended(reads: ReadonlySet<Read>, reached: boolean): void {
    const left = [...reads].filter((r) => this.#waiting.has(r))
    if (left.length === 0) return
    if (!reached) {
      this.#main.after(POINT_AGAIN_MS, () => { for (const r of left) if (this.#waiting.has(r)) this.#ask(r) })
      return
    }
    for (const r of left) {
      this.#holds(r.places)
      r.places = NONE
      r.point = false
      if (r.called > r.run.held) r.run.held = r.called
      this.#again(r)
    }
  }

  /** One more look at a read that waits: its end, if that gave its answer or threw. */
  #again(r: Read): void {
    let end = (): void => { r.ok(r.value) }
    try {
      if (!this.#look(r)) return
    } catch (e) {
      end = () => { r.err(e) }
    }
    r.run.given.ended(r.n, 0)
    end()
  }

  /** A take told of `group`. Gives whether a read waits here, so that `taken()` is owed. */
  told(group: number): boolean {
    if (this.#waiting.size === 0) return false
    this.#told.add(group)
    return true
  }

  /** The turn's takes are in: each read that waits for a group they told of looks again. */
  taken(): void {
    for (const r of [...this.#waiting]) if ((r.group === null || this.#told.has(r.group)) && this.#waiting.has(r)) this.#again(r)
    this.#told.clear()
  }

  /** The resource closed, or the server stopped: what waits ends `closed`. */
  close(): void {
    this.#closed = true
    for (const r of [...this.#waiting]) r.err(closed(this.#main.name, r.row === undefined ? [] : [r.row, ...r.path]))
  }
}

const closed = (name: string, key: readonly Step[]): FeroError =>
  refused('closed', name, { key: key.map(String), detail: 'close() while a handler\'s get() waited' })

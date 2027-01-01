// The deriver's reader (server/derive/DESIGN.md 2.1 step 5): one life's SUBs over call 3, one a
// source group, in log mode from the life's cursors, and the queue of change records they bring.
//
// Each SUB names the slots of its group whose cursor is above 0, at epoch 0, since slice 1 raises
// no epoch. A group with none names its first slot at 0: an empty cursor in log mode reads from
// now, and a slot left out reads 0. The server sends each group's committed batches whole, in
// offset order, from its local ring or, below the ring, from the group's log; the reader learns
// its records only from those batches, never from notices.
//
// Per source slot the reader keeps the last sequence read, at first the slot's cursor. A record
// at or below it is dropped, so the overlap of a resume goes too. A change record is queued, every
// group's in one queue in the order they came, which keeps each slot's order; an outcome or a bare
// mark only moves the place read. The first end, a SUB's or a batch that does not read, stops the
// reader, and the life ends with it.
//
// With the source's rows (rows.ts), a SUB reads from each slot's place in them, which may be below
// the life's cursor: a change record at or below the cursor is folded into the rows and not queued.
import { rule } from '../../client/src/rule.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { EXPIRED } from '../../client/src/codec/code.ts'
import { type End, LOG, WHOLE, putSub } from '../../client/src/codec/flow.ts'
import { readBatch } from '../../client/src/codec/batch.ts'
import { type Change } from '../../client/src/codec/change.ts'
import { type SlotAt } from '../../client/src/codec/cursor.ts'
import { SLOTS, slotOfStep } from '../../client/src/codec/slot.ts'
import { type Rows } from './rows.ts'

/** A local reader as call 3 serves it: what the server's main thread hands on to it. */
export interface Fed {
  /** One committed batch of the group, whole; its bytes are good until the next take. */
  batch(group: { readonly id: Uint8Array, readonly group: number }, batch: Uint8Array): void
  /** The server ended the subscription. */
  end(end: End): void
}

/** Call 3, as a life uses it. */
export interface Feed {
  /** A sub number no other subscription of this process holds. */
  nextSub(): number
  /** One SUB message, whole, on local link 0, with its reader. */
  sub(message: Uint8Array, reader: Fed): void
  /** Closes a subscription the life made that the server has not ended. */
  close(sub: number): void
}

/** The source as a life reads it. */
export interface Source {
  readonly name: string
  /** Its resource id: 16 bytes. */
  readonly id: Uint8Array
  /** How many groups split its slots, evenly. */
  readonly groups: number
}

/** A change record for `fn`: its source slot, its slot sequence, the change and its batch's writer time. */
export interface Rec {
  readonly s: number
  readonly q: number
  readonly change: Change
  readonly time: number
}

/** Why the reader stopped: the server ended a SUB, or a batch did not read. */
export type Stop = { readonly kind: 'end', readonly end: End } | { readonly kind: 'fault', readonly error: unknown }

/** The source slots group `g` of `n` holds, from the first to past the last: `n` groups split the slots evenly. */
export const slotsOf = (g: number, n: number): readonly [number, number] => {
  if (!(Number.isInteger(n) && n >= 1 && SLOTS % n === 0 && Number.isInteger(g) && g >= 0 && g < n)) {
    throw new RangeError(`fero: group ${g} of ${n}, which do not split ${SLOTS} slots evenly`)
  }
  const w = SLOTS / n
  return [g * w, (g + 1) * w]
}

/** One life's SUBs and their queue. */
export class SourceReader {
  readonly #feed: Feed
  /** Per source slot, the last sequence read; a slot with none reads 0. */
  readonly #read = new Map<number, number>()
  /** Per source slot, the life's cursor: with `rows`, a record at or below it is folded and not queued. */
  readonly #from: ReadonlyMap<number, number>
  readonly #rows: Rows | null
  readonly #queue: Rec[] = []
  #head = 0
  /** The subscriptions the server has not ended. */
  readonly #open = new Set<number>()
  #stop: Stop | null = null
  #closed = false
  #wake: (() => void) | null = null
  readonly #queued: (s: number, q: number) => void
  readonly #stopped: (why: Stop) => void

  /**
   * Opens one SUB per source group from `cursors`. `queued` hears of each change record queued,
   * its slot and sequence; `stopped` hears of the reader's first end at once, so the life ends
   * while `fn` still runs. A cursor past a safe sequence is refused before any SUB; a SUB that
   * throws closes those already open before the throw goes on.
   */
  constructor(o: {
    feed: Feed, source: Source, cursors: ReadonlyMap<number, bigint>, rows?: Rows | null,
    queued: (s: number, q: number) => void, stopped?: (why: Stop) => void,
  }) {
    this.#feed = o.feed
    this.#queued = o.queued
    this.#stopped = o.stopped ?? (() => undefined)
    for (const [s, c] of o.cursors) {
      if (!(Number.isInteger(s) && s >= 0 && s < SLOTS)) throw new RangeError(`fero: a cursor at slot ${s}`)
      if (c < 0n || c > BigInt(Number.MAX_SAFE_INTEGER)) throw new RangeError(`fero: a cursor of ${c} at slot ${s}, past any sequence a record holds`)
      if (c > 0n) this.#read.set(s, Number(c))
    }
    this.#rows = o.rows ?? null
    this.#from = new Map(this.#read)
    // Off, the rows begin empty at the cursors.
    if (this.#rows !== null && rule('derive-rows.2', () => true, false)) {
      this.#read.clear()
      for (const [s, q] of this.#rows.place()) this.#read.set(s, q)
    }
    const slots = [...this.#read.keys()].sort((a, b) => a - b)
    try {
      this.#subs(o.source, slots)
    } catch (e) {
      this.close()
      throw e
    }
  }

  /** One SUB per source group: each is open from its `sub` call, so one that throws is not. */
  #subs(source: Source, slots: readonly number[]): void {
    for (let g = 0; g < source.groups; g++) {
      const [first, past] = slotsOf(g, source.groups)
      const cursor: SlotAt[] = slots.filter((s) => s >= first && s < past).map((s) => ({ slot: s, at: { epoch: 0, seq: this.#read.get(s) as number } }))
      if (cursor.length === 0) cursor.push({ slot: first, at: { epoch: 0, seq: 0 } })
      const sub = this.#feed.nextSub()
      const w = new Writer(64 + cursor.length * 8)
      putSub(w, { sub, resource: source.id, selector: WHOLE, mode: LOG, group: g, cursor, key: null })
      let ended = false
      this.#feed.sub(w.copy(), {
        batch: (_group, b) => { this.#batch(g, first, past, b) },
        end: (e) => {
          // Expired ends the reader: it reads no further, and `stopped` tells its caller
          // (`subscribe.22`). Off, the reader passes it over and reads on.
          if (!rule('subscribe.22', () => true, e.code !== EXPIRED)) return
          ended = true
          this.#open.delete(sub)
          this.#halt({ kind: 'end', end: e })
        },
      })
      // A SUB the server ended inside the call is not open.
      if (!ended) this.#open.add(sub)
    }
  }

  /** Records queued and not yet given out. */
  get lag(): number { return this.#queue.length - this.#head }

  /** Per source slot, the last sequence read. */
  place(): ReadonlyMap<number, number> { return new Map(this.#read) }

  /** The next change record, or why the reader stopped: a stop comes before any record still queued. */
  async next(): Promise<Rec | Stop> {
    for (;;) {
      if (this.#stop !== null) return this.#stop
      if (this.#head < this.#queue.length) {
        const r = this.#queue[this.#head++] as Rec
        if (this.#head === this.#queue.length) {
          this.#queue.length = 0
          this.#head = 0
        }
        return r
      }
      await new Promise<void>((ok) => { this.#wake = ok })
    }
  }

  /** The life's end: each SUB the server has not ended is closed, and nothing more is read. */
  close(): void {
    if (this.#closed) return
    this.#closed = true
    for (const sub of this.#open) this.#feed.close(sub)
    this.#open.clear()
    this.#poke()
  }

  /** One batch of group `g`, which holds slots `first` to below `past`. */
  #batch(g: number, first: number, past: number, bytes: Uint8Array): void {
    if (this.#stop !== null || this.#closed) return
    try {
      const b = readBatch(bytes)
      if (b.head.group !== g) throw new Error(`fero: a batch of group ${b.head.group} on the deriver's SUB of group ${g}`)
      const passed: Rec[] = []
      for (const rec of b.records) {
        const body = rec.body
        let s: number
        if (body.kind === 'change') s = slotOfStep(body.change.rows[0] as string | number)
        else if (body.kind === 'outcome') s = slotOfStep(body.rows[0] as string | number)
        else if (body.kind === 'mark') s = body.slot
        // A kind a reader may skip: no slice 1 writer makes one.
        else continue
        if (s < first || s >= past) throw new Error(`fero: a record of slot ${s} in a batch of group ${g}`)
        if (rec.seq <= (this.#read.get(s) ?? 0)) continue
        this.#read.set(s, rec.seq)
        if (body.kind !== 'change') continue
        const r: Rec = { s, q: rec.seq, change: body.change, time: b.head.time }
        if (rec.seq <= (this.#from.get(s) ?? 0)) {
          passed.push(r)
          continue
        }
        this.#queue.push(r)
        this.#queued(s, rec.seq)
      }
      if (passed.length > 0) this.#rows?.pass(passed)
    } catch (e) {
      this.#halt({ kind: 'fault', error: e })
      return
    }
    this.#poke()
  }

  #halt(why: Stop): void {
    if (this.#stop === null && !this.#closed) {
      this.#stop = why
      this.#stopped(why)
    }
    this.#poke()
  }

  #poke(): void {
    const w = this.#wake
    this.#wake = null
    w?.()
  }
}

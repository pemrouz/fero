// The seam to `data` 5's backing (server/DESIGN.md 2.8): the one file of server/ that loads `data`
// (the server page's wall 2). A server's rows live in the kernel's row store as bytes; `data` reads
// them through a `RowBacking` and hears of each take through a `Teller`.
//
//   lifeData()   a maker of backed sources for one server life, all on one `data` Runtime of the
//                life's; the shell gives it to the life's main thread, which makes a resource's
//                source at the first read of a handle's `data`
//   Backing      one resource's RowBacking, over both its groups: each call is one call 6 form,
//                or call 7
//   tell()       one take's kind 7 and kind 8 items of the resource, told to `data` as one commit
//                while `data` listens and the take is a listened one
//
// A key `data` reads is the text of a row key of exactly one text step (`data-backing.5`). A read
// never takes: the backing makes no call 2 (B1), so every read is as of the last take
// (`row-store.3`). The backing keeps bytes and numbers alone, never a row `data` made
// (`fold-all.6`).
import { Runtime, backed, node, type ReadonlyData, type RowBacking, type RowNumber, type RowRead, type Teller } from 'data'
import { rule } from '../client/src/rule.ts'
import { Reader, Writer } from '../client/src/codec/num.ts'
import { type Step, putSteps, readSteps } from '../client/src/codec/change.ts'
import { type Parts, readPosition, versionNumber } from '../client/src/codec/version.ts'
import { ARRAY, BYTES, DEPTH_MAX, FALSE, FLOAT, INT, NULL, OBJECT, PAST_BASE, TEXT, TRUE, UNDEFINED } from '../client/src/codec/value.ts'
import { AGAIN, NOTICES } from './items.ts'
import type { FieldList, FieldPath, ReadQuery, RowKey } from './line.ts'

/** A server resource's rows as app code reads them: `data`'s handle, read-only, keyed by text. */
export type Data = ReadonlyData<Record<string, unknown>>

/** A resource's calls 6 and 7, bound to its number: what its backing reads and listens by. */
export interface ResLine {
  read(q: ReadQuery, buf: Uint8Array): number
  listen(on: boolean, fields: FieldList | null): void
}

/** One kind 7 or kind 8 item of a take, for its resource's backing: its kind, and its body past the group. */
export interface ToldItem { readonly kind: typeof NOTICES | typeof AGAIN, readonly group: number, readonly body: Uint8Array }

/**
 * What a tell came to: nothing told (`data` does not listen, or the take is lean), told, or told
 * with an `end()` that threw while the source stayed whole: a sink's or a view's throw in a
 * commit that completed, for the fault printer.
 */
export type Telling = 'none' | 'told' | { readonly threw: unknown }

/** A resource's backed source, as the main thread holds it. */
export interface Backed {
  /** The handle app code reads: a fresh source once user code disposed the last one. */
  readonly data: Data
  /**
   * Tells one take's items of the resource. Each body is a view of `bytes`. Throws when the take
   * cannot be told: an item that does not read, a refusal of `data`'s, or a source that broke; each
   * is Node's fault or `data`'s, never the app's.
   */
  tell(bytes: Uint8Array, items: readonly ToldItem[]): Telling
  /** The close: the source disposed, so its last call 7 goes while the resource is open; then every call refused. */
  close(): void
}

/** Makes `name`'s backed source over its calls 6 and 7. */
export type MakeData = (name: string, io: ResLine) => Backed

/** A read's room at first, and the most it grows to: a row may reach 64 MB. */
const ROOM = 64 << 10
const ROOM_MAX = 128 << 20

/** SHAPES 10.6 field 1's bits: the row before follows, the row left as it was, the row taken out. */
const BEFORE = 4, SAME = 8, OUT = 32

/** A row key of one text step, as SHAPES 5.1's row-key list. */
const keyBytes = (key: string): RowKey => {
  const w = new Writer(key.length + 8)
  putSteps(w, [key])
  return w.copy()
}

/** A field path of one text step (pick 7). */
const fieldPath = (f: string): FieldPath => keyBytes(f)

/**
 * The text key of a row key read from call 6, the row number beside it (pick 6). A key of any
 * other shape throws: `data` breaks the source, naming it.
 */
const rowText = (steps: readonly Step[], num: number): string => {
  const k = steps[0]
  if (steps.length !== 1 || typeof k !== 'string') {
    throw new Error("fero: a row's key is not one text step: a backed resource's keys are (SHAPES 5.1)")
  }
  // Off, the key given out is the row number's text, which differs from server to server.
  return rule('data-backing.5', () => k, String(num))
}

/** Steps over one value (SHAPES 4) by its tags, making nothing: the backing finds where its bytes end. */
const skipValue = (r: Reader, depth = 0): void => {
  const tag = r.u8()
  switch (tag) {
    case NULL: case UNDEFINED: case FALSE: case TRUE: return
    case INT: r.varintOrBig(); return
    case FLOAT: r.take(8); return
    case TEXT: case BYTES: r.take(r.varintOrBig()); return
    case OBJECT: case ARRAY: {
      if (depth >= DEPTH_MAX) throw new Error('fero: a value past 60 objects and arrays deep')
      const count = r.varintOrBig()
      for (let k = 0; k < count; k++) {
        if (tag === OBJECT) r.take(r.varintOrBig())
        skipValue(r, depth + 1)
      }
      return
    }
    default:
      // A tag past the base set carries its body's length; `data`'s decoder refuses it.
      if (tag < PAST_BASE) throw new Error(`fero: a value of tag ${tag}`)
      r.take(r.varintOrBig())
  }
}

/** A version's two parts, read into one object the backing keeps (2.8): it makes none a notice. */
const PARTS: Parts = { epoch: 0, seq: 0 }

/** The first epoch whose versions are no exact JavaScript number (`versionNumber`; 2.8). */
const EPOCH_UNSAFE = 64

/** A version (SHAPES 3.1) read as `data` takes one: a number. One past epoch 63 is no number (pick 26). */
const versionOf = (r: Reader): number => {
  const p = readPosition(r, PARTS)
  if (p.epoch >= EPOCH_UNSAFE) {
    throw new Error('fero: a version past epoch 63 cannot be told to data, whose versions are numbers (server/DESIGN.md 7.2)')
  }
  return versionNumber(p.epoch, p.seq)
}

/** One resource's backing. */
export class Backing implements RowBacking {
  readonly #name: string
  readonly #io: ResLine
  #teller: Teller | null = null
  #room = new Uint8Array(ROOM)
  /** A pass's buffer, and whether a pass holds it now (a pass inside a visit gets its own). */
  #passRoom = new Uint8Array(ROOM)
  #passing = false
  /** Whether `data` listens, as its last `listen` said; whether the resource is closed. */
  #on = false
  #closed = false
  /** Each told item's calls, flat: a kind 8 row is [-1, num, pat, plen], a notice [flags, num, ver, at, len, pat, plen]. */
  readonly #ops: number[] = []
  /** Whether each group's items in the take being read are listened, by group number. */
  readonly #groups = new Map<number, boolean>()
  /** The source made over this backing, once `backed()` gave it. */
  data: Data | null = null

  constructor(name: string, io: ResLine) {
    this.#name = name
    this.#io = io
  }

  #open(): void {
    if (this.#closed) throw new Error(`fero: ${this.#name} is closed: its backing reads no more`)
  }

  /** Call 6, into the room, grown while nothing fits; gives the bytes filled. */
  #read(q: ReadQuery, pass = false): Uint8Array {
    this.#open()
    for (;;) {
      const room = pass ? this.#passRoom : this.#room
      const n = this.#io.read(q, room)
      if (n > 0 && n <= room.length && Number.isInteger(n)) return room.subarray(0, n)
      // Only 0 says the room was too small (SHAPES 10.1, call 6); any other answer is a fault of the line.
      if (n !== 0) throw new Error(`fero: call 6 gave ${n} bytes into a room of ${room.length}, where a count within it or 0 is the answer`)
      if (room.length >= ROOM_MAX) throw new Error(`fero: a read of ${this.#name} past ${ROOM_MAX} bytes`)
      if (pass) this.#passRoom = new Uint8Array(room.length * 2)
      else this.#room = new Uint8Array(room.length * 2)
    }
  }

  /** Binds a source's teller: once, or again when user code disposed the source before it (pick 23). */
  bind(t: Teller): void {
    if (this.#teller !== null && !this.gone()) throw new Error(`fero: ${this.#name}'s backing bound twice`)
    this.#teller = t
  }

  /**
   * Whether user code disposed the source while the resource is open and the source stayed whole:
   * the next read of `data` makes a fresh one (pick 23). A broken source is kept, so its fault
   * reaches the app, and the close's disposal ends it for good.
   */
  gone(): boolean {
    const n = this.#node()
    return !this.#closed && n !== undefined && n.disposed === true && n.broken === false
  }

  /** The source's node, whose `broken` and `disposed` `data` 5's types leave out (7.2). */
  #node(): { readonly broken?: unknown, readonly disposed?: unknown } | undefined {
    const d = this.data
    if (d === null) return undefined
    return (d as unknown as Record<symbol, unknown>)[node] as { readonly broken?: unknown, readonly disposed?: unknown } | undefined
  }

  /** Form 4: the rows there as of the last take, both groups'. */
  size(): number {
    const b = this.#read({ form: 'count' })
    const r = new Reader(b)
    const n = r.varint()
    if (!r.done()) throw new Error('fero: bytes after call 6\'s count')
    return n
  }

  /** Form 1 for one key: the reader at its row number, or null for no row. */
  #byKey(key: string): Reader | null {
    const b = this.#read({ form: 'key', keys: [keyBytes(key)] })
    const r = new Reader(b)
    const there = r.u8()
    if (there === 0) {
      if (!r.done()) throw new Error('fero: bytes after call 6\'s "no row"')
      return null
    }
    if (there !== 1) throw new Error(`fero: call 6 form 1 gave ${there}, not 0 or 1`)
    return r
  }

  /** Fills `out` with the row the reader is at: its version, then its bytes, to the end. */
  #fill(r: Reader, out: RowRead): void {
    out.ver = versionOf(r)
    const at = r.at
    skipValue(r)
    out.buf = r.b
    out.at = at
    out.len = r.at - at
  }

  find(key: string, out: RowRead): boolean {
    const r = this.#byKey(key)
    if (r === null) return false
    out.num = r.varint() as RowNumber
    this.#fill(r, out)
    if (!r.done()) throw new Error('fero: bytes after call 6\'s row')
    return true
  }

  numOf(key: string): RowNumber | -1 {
    const r = this.#byKey(key)
    return r === null ? -1 : r.varint() as RowNumber
  }

  /** Form 2 for one number: the place's key (null for no place), and the reader at what follows. */
  #byNumber(num: number): { key: string | null, r: Reader } {
    const r = new Reader(this.#read({ form: 'number', numbers: [num] }))
    const steps = readSteps(r)
    return { key: steps.length === 0 ? null : rowText(steps, num), r }
  }

  read(num: RowNumber, out: RowRead): boolean {
    const { key, r } = this.#byNumber(num)
    if (key === null) return false
    const there = r.u8()
    if (there === 0) return false
    if (there !== 1) throw new Error(`fero: call 6 form 2 gave ${there}, not 0 or 1`)
    out.num = num
    out.key = key
    this.#fill(r, out)
    if (!r.done()) throw new Error('fero: bytes after call 6\'s row')
    return true
  }

  keyOf(num: RowNumber): string | undefined {
    return this.#byNumber(num).key ?? undefined
  }

  /** Form 3 over the whole resource, from cursor 0 until a cursor of 0, each row visited in turn. */
  pass(out: RowRead, visit: () => void): void {
    const own = !this.#passing
    const keep = this.#passRoom
    // A pass inside a visit reads into a room of its own, so it writes over no row of the outer pass.
    if (!own) this.#passRoom = new Uint8Array(ROOM)
    this.#passing = true
    try {
      let cursor = 0
      do {
        const r = new Reader(this.#read({ form: 'pass', cursor, partition: null }, true))
        while (r.u8() === 1) {
          const steps = readSteps(r)
          const num = r.varint()
          out.num = num as RowNumber
          out.key = rowText(steps, num)
          this.#fill(r, out)
          visit()
        }
        const next = r.varint()
        if (!r.done()) throw new Error('fero: bytes after call 6\'s cursor')
        if (next !== 0 && next <= cursor) throw new Error(`fero: a pass went from cursor ${cursor} to ${next}`)
        cursor = next
      } while (cursor !== 0)
    } finally {
      if (own) this.#passing = false
      else this.#passRoom = keep
    }
  }

  listen(on: boolean, fields: readonly string[] | null): void {
    this.#open()
    this.#on = on
    // Off, no call 7: the kernel's takes stay lean, so nothing is told (`data-backing.3`).
    rule('data-backing.3', () => {
      this.#io.listen(on, on && fields !== null && fields.length > 0 ? fields.map(fieldPath) : null)
    })
  }

  /**
   * Reads every item whole into `#ops` (pick 10): true when a group's items are listened, false
   * when all are lean. A group's items not all listened or all lean are Node's fault, and a lean
   * group's are passed over beside a listened one's (pick 9).
   */
  #items(bytes: Uint8Array, items: readonly ToldItem[]): boolean {
    const ops = this.#ops
    ops.length = 0
    const groups = this.#groups
    groups.clear()
    let any = false
    for (const it of items) {
      const from = ops.length
      const listened = this.#item(bytes, it, groups)
      if (listened) any = true
      else ops.length = from
    }
    return any
  }

  /** One item read whole, its ops pushed; whether its group's items are listened. */
  #item(bytes: Uint8Array, it: ToldItem, groups: Map<number, boolean>): boolean {
    const ops = this.#ops
    let listened = groups.get(it.group) ?? null
    const agree = (l: boolean): void => {
      if (listened !== null && listened !== l) throw new Error(`fero: a take of ${this.#name} with listened and lean items`)
      listened = l
      groups.set(it.group, l)
    }
    const from = it.body.byteOffset - bytes.byteOffset
    if (it.body.buffer !== bytes.buffer || from < 0 || from + it.body.length > bytes.length) throw new Error('fero: a told item outside its take\'s bytes')
    const r = new Reader(bytes, from, from + it.body.length)
    if (it.kind === AGAIN) {
      agree(true)
      let last = -1
      while (!r.done()) {
        const num = r.varint()
        if (num <= last) throw new Error(`fero: a read-again item names row ${num} after row ${last}`)
        last = num
        const there = r.u8()
        if (there === 1) {
          r.varintOrBig()
          r.varintOrBig()
          const at = r.at
          skipValue(r)
          ops.push(-1, num, at, r.at - at)
        } else if (there === 0) {
          ops.push(-1, num, r.at - 1, 0)
        } else {
          throw new Error(`fero: a read-again row of ${there}, not 0 or 1`)
        }
      }
      return true
    }
    let first = true
    while (!r.done()) {
      const flags = r.u8()
      // A take is listened when its first notice carries the row before (SHAPES 10.6).
      if (first) agree((flags & BEFORE) !== 0)
      first = false
      const num = r.varint()
      const ver = versionOf(r)
      let at = -1, len = 0, pat = -1, plen = 0
      if (listened === true && (flags & (SAME | OUT)) === 0) {
        at = r.at
        skipValue(r)
        len = r.at - at
      }
      if ((flags & BEFORE) !== 0) {
        if (listened !== true) throw new Error('fero: a lean take with a row before')
        pat = r.at
        if (r.b[r.at] === 0) r.at++
        else {
          skipValue(r)
          plen = r.at - pat
        }
      }
      ops.push(flags, num, ver, at, len, pat, plen)
    }
    return listened === true
  }

  tell(bytes: Uint8Array, items: readonly ToldItem[]): Telling {
    this.#open()
    const t = this.#teller
    if (t === null) throw new Error(`fero: ${this.#name}'s backing is not bound`)
    if (!this.#on || items.length === 0) return 'none'
    // A lean take was made before its thread heard `data` listen: reads show it, or its rows come
    // again at a later take (server/DESIGN.md 2.8).
    if (!this.#items(bytes, items)) return 'none'
    const ops = this.#ops
    try {
      t.begin(bytes)
      for (let k = 0; k < ops.length;) {
        if (ops[k] === -1) {
          t.again(ops[k + 1] as RowNumber, ops[k + 2] as number, ops[k + 3] as number)
          k += 4
        } else {
          t.notice(ops[k] as number, ops[k + 1] as RowNumber, ops[k + 2] as number, ops[k + 3] as number, ops[k + 4] as number, ops[k + 5] as number, ops[k + 6] as number)
          k += 7
        }
      }
    } catch (e) {
      // Every begin ends in end or abort, on every path (pick 11); abort after a refusal does nothing more.
      t.abort(e instanceof Error ? e.message : String(e))
      throw e
    } finally {
      ops.length = 0
    }
    try {
      t.end()
    } catch (e) {
      if (this.#broken()) throw e
      return { threw: e }
    }
    return 'told'
  }

  /** Whether the source broke: `data` 5's backed source says so on its node, a name its types leave out (7.2). */
  #broken(): boolean {
    return this.data === null || this.#node()?.broken !== false
  }

  close(): void {
    if (this.#closed) return
    // Disposed first, so its call 7 off goes while the resource is open (pick 3). Closed whether or
    // not the dispose throws (pick 28).
    try {
      this.data?.dispose()
    } finally {
      this.#closed = true
    }
  }
}

/**
 * A maker of backed sources for one server life (picks 1 and 2): every source it makes commits on
 * one Runtime, made at its first source.
 */
export const lifeData = (): MakeData => {
  let runtime: Runtime | null = null
  return (name, io) => {
    const rt = runtime ??= new Runtime()
    const b = new Backing(name, io)
    const make = (): Data => {
      const d = backed(b, { runtime: rt, name }) as Data
      b.data = d
      return d
    }
    make()
    return {
      get data(): Data {
        if (b.gone()) make()
        return b.data as Data
      },
      tell: (bytes, items) => b.tell(bytes, items),
      close: () => { b.close() },
    }
  }
}

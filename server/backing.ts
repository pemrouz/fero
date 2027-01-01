// The seam to `data` 5's backing (server/DESIGN.md 2.8): the one file of server/ that loads `data`
// (the server page's wall 2). A server's rows live in the kernel's row store as bytes; `data` reads
// them through a `RowBacking` and hears of each take through a `Teller`.
//
//   lifeData()   a maker of backed sources for one server life, all on one `data` Runtime of the
//                life's; the shell gives it to the life's main thread, which makes a resource's
//                source at the first read of a handle's `data`
//   Backing      one resource's RowBacking, over both its groups: each call is one call 6 form,
//                or call 7. With its rows in groups, `data` names a row by its partition and its
//                own key (spec/GROUPED.md)
//   tell()       one take's kind 7 and kind 8 items of the resource, told to `data` as one commit
//                while `data` listens and the take is a listened one
//
// A key `data` reads is a text step of a row's key (`data-backing.5`). A read
// never takes: the backing makes no call 2 (B1), so every read is as of the last take
// (`row-store.3`). The backing keeps bytes and numbers alone, never a row `data` made
// (`fold-all.6`).
import { Runtime, backed, node, rowOf, type Commit, type Fam, type Link, type LinkOpts, type PairCommit, type ReadonlyData, type ReadonlyGroupedData, type RowBacking, type RowNumber, type RowRead, type Teller } from 'data'
import { rule } from '../client/src/rule.ts'
import { Reader } from '../client/src/codec/num.ts'
import { readSteps } from '../client/src/codec/change.ts'
import { type Parts, readPosition, versionNumber } from '../client/src/codec/version.ts'
import { freeze } from '../client/src/data.ts'
import { View } from '../client/src/view.ts'
import type { Rows } from '../client/src/types.ts'
import { ARRAY, BYTES, DEPTH_MAX, FALSE, FLOAT, INT, NULL, OBJECT, PAST_BASE, TEXT, TRUE, UNDEFINED } from '../client/src/codec/value.ts'
import { AGAIN, NOTICES } from './items.ts'
import type { FieldList, FieldPath, ReadQuery } from './line.ts'
import { Room, stepBytes } from './rows.ts'

/**
 * A server resource's rows as app code reads them: `data`'s handle, read-only, keyed by text. Its
 * `connect(fn)` gives `fn` the rows, frozen, as a client's does, and so does a view's of it.
 */
export type ServerData<Row = any> = { connect(fn: (rows: Rows<Row>, c: Commit<Row>) => unknown, opts?: LinkOpts): Link<Rows<Row>> } & ReadonlyData<Record<string, Row>>
/** The same of rows in groups: each room by its key, its rows in it. */
export type GroupedServerData<Row = any> = { connect(fn: (rows: Rows<Rows<Row>>, c: PairCommit<Row>) => unknown, opts?: LinkOpts): Link<Rows<Rows<Row>>> } & ReadonlyGroupedData<Row, false, 'backed'>
/** @internal */
export type Data = ServerData<unknown>

/** A resource's calls 6 and 7, bound to its number: what its backing reads and listens by. @internal */
export interface ResLine {
  read(q: ReadQuery, buf: Uint8Array): number
  listen(on: boolean, fields: FieldList | null): void
}

/** One kind 7 or kind 8 item of a take, for its resource's backing: its kind, and its body past the group. @internal */
export interface ToldItem { readonly kind: typeof NOTICES | typeof AGAIN, readonly group: number, readonly body: Uint8Array }

/**
 * What a tell came to: nothing told (`data` does not listen, or the take is lean), told, or told
 * with an `end()` that threw while the source stayed whole: a sink's or a view's throw in a
 * commit that completed, for the fault printer.
 * @internal
 */
export type Telling = 'none' | 'told' | { readonly threw: unknown }

/** A resource's backed source, as the main thread holds it. @internal */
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

/** Makes `name`'s backed source over its calls 6 and 7, its rows' keys of `depth` steps. @internal */
export type MakeData = (name: string, io: ResLine, depth: number) => Backed

/** SHAPES 10.6 field 1's bits: the row before follows, the row left as it was, the row taken out. */
const BEFORE = 4, SAME = 8, OUT = 32

/** A field path of one text step (pick 7). */
const fieldPath = (f: string): FieldPath => stepBytes(f)

/** A row's own key, of `key` as call 6 gave it, which `data` gives out as its text (pick 6). Off, the row number's, which differs from server to server. */
const ownKey = (key: readonly string[], num: number): string => rule('data-backing.5', () => key[key.length - 1] as string, String(num))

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

/** One resource's backing. @internal */
export class Backing implements RowBacking {
  readonly #name: string
  readonly #depth: number
  readonly #io: ResLine
  #teller: Teller | null = null
  /** What a read by key, by number or of the count fills, and what a pass does: a pass's visits read too. */
  readonly #room: Room
  readonly #passRoom: Room
  /** Whether a pass holds `#passRoom` now: a pass inside a visit gets a room of its own. */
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

  constructor(name: string, io: ResLine, depth: number) {
    this.#name = name
    this.#depth = depth
    this.#io = io
    this.#room = this.#newRoom()
    this.#passRoom = this.#newRoom()
  }

  #newRoom(): Room {
    return new Room(this.#name, this.#depth, (q, buf) => {
      this.#open()
      return this.#io.read(q, buf)
    })
  }

  #open(): void {
    if (this.#closed) throw new Error(`fero: ${this.#name} is closed: its backing reads no more`)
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
    const r = new Reader(this.#room.read({ form: 'count' }))
    const n = r.varint()
    if (!r.done()) throw new Error('fero: bytes after call 6\'s count')
    return n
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

  /** The row at a key, which goes before `out`: in groups its partition's and its own. */
  find(...a: [key: string, out: RowRead] | [part: string, key: string, out: RowRead]): boolean {
    const out = a.pop() as RowRead
    const r = this.#room.byKey(a as unknown as string[])
    if (r === null) return false
    out.num = r.varint() as RowNumber
    this.#fill(r, out)
    if (!r.done()) throw new Error('fero: bytes after call 6\'s row')
    return true
  }

  numOf(...key: [key: string] | [part: string, key: string]): RowNumber | -1 {
    const r = this.#room.byKey(key)
    return r === null ? -1 : r.varint() as RowNumber
  }

  /** Form 2 for one number: the place's key (null for no place), and the reader at what follows. */
  #byNumber(num: number): { key: readonly string[] | null, r: Reader } {
    const r = new Reader(this.#room.read({ form: 'number', numbers: [num] }))
    const steps = readSteps(r)
    return { key: steps.length === 0 ? null : this.#room.key(steps), r }
  }

  /** Names in `out` the row `num` of `key`. */
  #named(out: RowRead, key: readonly string[], num: number): void {
    out.num = num as RowNumber
    out.part = key[0] as string
    out.key = ownKey(key, num)
  }

  read(num: RowNumber, out: RowRead): boolean {
    const { key, r } = this.#byNumber(num)
    if (key === null) return false
    const there = r.u8()
    if (there === 0) return false
    if (there !== 1) throw new Error(`fero: call 6 form 2 gave ${there}, not 0 or 1`)
    this.#named(out, key, num)
    this.#fill(r, out)
    if (!r.done()) throw new Error('fero: bytes after call 6\'s row')
    return true
  }

  keyOf(num: RowNumber): string | undefined {
    const { key } = this.#byNumber(num)
    return key === null ? undefined : ownKey(key, num)
  }

  /** The partition of `num`, which `data` asks in groups. */
  partOf(num: RowNumber): string | undefined { return this.#byNumber(num).key?.[0] }

  /** Form 3 over the whole resource, or over `part`, each row visited in turn. */
  pass(out: RowRead, visit: () => void, part?: string): void {
    const own = !this.#passing
    // A pass inside a visit reads into a room of its own, so it writes over no row of the outer pass.
    const room = own ? this.#passRoom : this.#newRoom()
    this.#passing = true
    try {
      room.pass((r) => {
        const key = room.key(readSteps(r))
        this.#named(out, key, r.varint())
        this.#fill(r, out)
        visit()
      }, part)
    } finally {
      if (own) this.#passing = false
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
 * What a link on a whole resource, on one partition of it, or on a view of either holds in place of
 * `data`'s lens: the rows, as a client's link gives them (client/src/view.ts), each made from its
 * bytes when it is read; `keys` is what names a row under the lens. A row read alone is a trip to
 * the kernel's thread and back, so a listing of the keys reads every row in one pass, as the first
 * ask of a room among others reads the room, and a loop that asks for each next finds it here. They
 * are good till the next commit, and are let go at the end of the turn that listed them.
 */
const linked = (lens: any, keys: Fam, rt: Runtime): object => {
  const pair = keys === 'pair'
  /** The rows listed, by partition: of every one, or of each asked for; under '' where a row's key alone names it. */
  let rows = new Map<string, Map<string, unknown>>(), whole = false, at = -1
  const list = (part?: string): void => {
    const now = at === rt.seq
    if (now && (whole || (part !== undefined && rows.has(part)))) return
    if (!now || part === undefined) rows = new Map()
    whole = part === undefined
    if (part !== undefined) rows.set(part, new Map())
    // Nothing is held of a pass that throws.
    at = -1
    const from = pair && part !== undefined ? lens.at(part) : lens
    from.each((key: unknown, row: unknown, p: string) => {
      const own = rows.get(pair ? p : '')
      if (own === undefined) rows.set(p, new Map([[String(key), row]]))
      else own.set(String(key), row)
    })
    at = rt.seq
    queueMicrotask(() => { [rows, at] = [new Map(), -1] })
  }
  const room = (part: string) => {
    const row = (key: string): unknown =>
      freeze(at === rt.seq && (whole || rows.has(part)) ? rows.get(part)?.get(key) : pair ? rowOf(lens, part, key) : rowOf(lens, key))
    return { has: (key: string) => row(key) !== undefined, keys: () => { list(part); return [...rows.get(part)?.keys() ?? []] }, row }
  }
  if (!pair) return new View(room('')).proxy
  return new View({ has: (part) => { list(part); return (rows.get(part)?.size ?? 0) > 0 }, keys: () => { list(); return [...rows.keys()] }, room }).proxy
}

/**
 * A maker of backed sources for one server life (picks 1 and 2): every source it makes commits on
 * one Runtime, made at its first source.
 * @internal
 */
export const lifeData = (): MakeData => {
  let runtime: Runtime | null = null
  return (name, io, depth) => {
    const rt: Runtime = runtime ??= new Runtime({ linked: (lens, keys) => linked(lens, keys, rt) })
    const b = new Backing(name, io, depth)
    const make = (): void => { b.data = backed(b, { runtime: rt, name, ...(depth > 1 && { rows: 'grouped' }) }) as Data }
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

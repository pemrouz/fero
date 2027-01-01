// A resource's rows as call 6 gives them (SHAPES 10.1), read as of the last take: the room each
// read fills, and what a handler's `get()` takes from it (server/DESIGN.md 2.9; spec/METHODS.md
// pick 6). backing.ts reads through the same room, for `data`.
//
// Nothing is kept but the room: each read is one call 6 or, for every row, one pass, and each value
// is made then.
import { Reader, Writer } from '../client/src/codec/num.ts'
import { type Step, putSteps, readSteps } from '../client/src/codec/change.ts'
import { type Parts, readPosition } from '../client/src/codec/version.ts'
import { readValue } from '../client/src/codec/value.ts'
import { rowsObject } from '../client/src/get.ts'
import { past } from '../client/src/positions.ts'
import type { ReadQuery, RowKey } from './line.ts'

/** Call 6 of one resource, bound to its number. */
export type ReadLine = (q: ReadQuery, buf: Uint8Array) => number

/** A read's room at first, and the most it grows to: a row may reach 64 MB. */
const ROOM = 64 << 10
const ROOM_MAX = 128 << 20

/** Steps of text as SHAPES 5.1's list: a row's key, a partition's, or a field's path. */
export const stepBytes = (...steps: readonly string[]): RowKey => {
  const w = new Writer(steps[0]!.length + 16)
  putSteps(w, steps)
  return w.copy()
}

/**
 * What call 6 fills, for a resource whose rows' keys have `depth` text steps: one buffer, doubled
 * while a read does not fit. Each read writes over the one before.
 */
export class Room {
  readonly #name: string
  readonly depth: number
  readonly #read: ReadLine
  #buf: Uint8Array | null = null

  constructor(name: string, depth: number, read: ReadLine) {
    this.#name = name
    this.depth = depth
    this.#read = read
  }

  /** A row's key read from call 6: its text steps, its partition's first. A key of any other shape throws. */
  key(steps: readonly Step[]): readonly string[] {
    const last = this.depth - 1
    if (steps.length !== this.depth || typeof steps[0] !== 'string' || typeof steps[last] !== 'string') {
      throw new Error(`fero: a row's key is not ${last === 0 ? 'one text step' : 'two text steps'}: each key of ${this.#name} is (SHAPES 5.1)`)
    }
    return steps as readonly string[]
  }

  /** The bytes call 6 gave for `q`, a view of the room until its next read. */
  read(q: ReadQuery): Uint8Array {
    let buf = this.#buf ??= new Uint8Array(ROOM)
    for (;;) {
      const n = this.#read(q, buf)
      if (n > 0 && n <= buf.length && Number.isInteger(n)) return buf.subarray(0, n)
      // Only 0 says the room was too small (SHAPES 10.1, call 6); any other answer is a fault of the line.
      if (n !== 0) throw new Error(`fero: call 6 gave ${n} bytes into a room of ${buf.length}, where a count within it or 0 is the answer`)
      if (buf.length >= ROOM_MAX) throw new Error(`fero: a read of ${this.#name} past ${ROOM_MAX} bytes`)
      buf = this.#buf = new Uint8Array(buf.length * 2)
    }
  }

  /** Form 3 over the whole resource, or over `part`, from cursor 0 until a cursor of 0: `row` reads each, from its key on. */
  pass(row: (r: Reader) => void, part?: string): void {
    const partition = part === undefined ? null : stepBytes(part)
    let cursor = 0
    do {
      const r = new Reader(this.read({ form: 'pass', cursor, partition }))
      while (r.u8() === 1) row(r)
      const next = r.varint()
      if (!r.done()) throw new Error("fero: bytes after call 6's cursor")
      if (next !== 0 && next <= cursor) throw new Error(`fero: a pass went from cursor ${cursor} to ${next}`)
      cursor = next
    } while (cursor !== 0)
  }

  /** Form 1 for one row's key: the reader at its row number, or null for no row. */
  byKey(key: readonly string[]): Reader | null {
    const r = new Reader(this.read({ form: 'key', keys: [stepBytes(...key)] }))
    const there = r.u8()
    if (there === 0) {
      if (!r.done()) throw new Error('fero: bytes after call 6\'s "no row"')
      return null
    }
    if (there !== 1) throw new Error(`fero: call 6 form 1 gave ${there}, not 0 or 1`)
    return r
  }
}

/** What a handler reads at a key: a row's value, made for this read, and its version; or a whole room's rows, how many, and the newest one's version. */
export interface Row { readonly value: unknown, readonly at: Parts, readonly count: number }

/** The row at `key`, or the rows of the room it names; null with none there. */
export const rowOf = (room: Room, key: readonly string[]): Row | null => {
  if (key.length < room.depth) return roomOf(room, key[0] as string)
  const r = room.byKey(key)
  if (r === null) return null
  r.varint() // its row number, which never leaves the server
  const at = readPosition(r)
  const value = readValue(r)
  if (!r.done()) throw new Error("fero: bytes after call 6's row")
  return { value, at, count: 1 }
}

/** `fn` is given every row, or each of `part`'s: its key, its version and its value, made for this read. */
const eachRow = (room: Room, fn: (key: readonly string[], at: Parts, row: unknown) => void, part?: string): void => {
  room.pass((r) => {
    const key = room.key(readSteps(r))
    r.varint()
    fn(key, readPosition(r), readValue(r))
  }, part)
}

const roomOf = (room: Room, part: string): Row | null => {
  let newest: Parts | null = null, count = 0
  const value = rowsObject((put) => {
    eachRow(room, ([, key], at, row) => {
      if (newest === null || past(at, newest)) newest = at
      count++
      put(key as string, row)
    }, part)
  })
  return newest === null ? null : { value, at: newest, count }
}

/** Every row by its key, in groups each room's rows by its own: a handler's `get()` on the root. */
export const everyRow = (room: Room): Record<string, unknown> => {
  if (room.depth === 1) return rowsObject((put) => { eachRow(room, ([key], _at, row) => { put(key as string, row) }) })
  const parts = new Map<string, Map<string, unknown>>()
  eachRow(room, (key, _at, row) => {
    const [part, own] = key as [string, string]
    const rows = parts.get(part)
    if (rows === undefined) parts.set(part, new Map([[own, row]]))
    else rows.set(own, row)
  })
  return rowsObject((put) => {
    for (const [part, rows] of parts) put(part, rowsObject((own) => { rows.forEach((row, key) => { own(key, row) }) }))
  })
}

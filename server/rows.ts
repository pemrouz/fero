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
import type { ReadQuery, RowKey } from './line.ts'

/** Call 6 of one resource, bound to its number. */
export type ReadLine = (q: ReadQuery, buf: Uint8Array) => number

/** A read's room at first, and the most it grows to: a row may reach 64 MB. */
const ROOM = 64 << 10
const ROOM_MAX = 128 << 20

/** A row key of one text step, as SHAPES 5.1's row-key list. */
export const keyBytes = (key: string): RowKey => {
  const w = new Writer(key.length + 8)
  putSteps(w, [key])
  return w.copy()
}

/** A row key's one text step. A key of any other shape throws. */
export const textKeyOf = (steps: readonly Step[]): string => {
  const k = steps[0]
  if (steps.length !== 1 || typeof k !== 'string') {
    throw new Error("fero: a row's key is not one text step: a resource's keys are (SHAPES 5.1)")
  }
  return k
}

/** What call 6 fills: one buffer, doubled while a read does not fit. Each read writes over the one before. */
export class Room {
  readonly #name: string
  readonly #read: ReadLine
  #buf: Uint8Array | null = null

  constructor(name: string, read: ReadLine) {
    this.#name = name
    this.#read = read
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

  /** Form 3 over the whole resource, from cursor 0 until a cursor of 0: `row` reads each, from its key on. */
  pass(row: (r: Reader) => void): void {
    let cursor = 0
    do {
      const r = new Reader(this.read({ form: 'pass', cursor, partition: null }))
      while (r.u8() === 1) row(r)
      const next = r.varint()
      if (!r.done()) throw new Error("fero: bytes after call 6's cursor")
      if (next !== 0 && next <= cursor) throw new Error(`fero: a pass went from cursor ${cursor} to ${next}`)
      cursor = next
    } while (cursor !== 0)
  }

  /** Form 1 for one key: the reader at its row number, or null for no row. */
  byKey(key: string): Reader | null {
    const r = new Reader(this.read({ form: 'key', keys: [keyBytes(key)] }))
    const there = r.u8()
    if (there === 0) {
      if (!r.done()) throw new Error('fero: bytes after call 6\'s "no row"')
      return null
    }
    if (there !== 1) throw new Error(`fero: call 6 form 1 gave ${there}, not 0 or 1`)
    return r
  }
}

/** A row as a handler reads it: its value, made for this read, and its version. */
export interface Row { readonly value: unknown, readonly at: Parts }

/** The row `key`, or null with no row there. */
export const rowOf = (room: Room, key: string): Row | null => {
  const r = room.byKey(key)
  if (r === null) return null
  r.varint() // its row number, which never leaves the server
  const at = readPosition(r)
  const value = readValue(r)
  if (!r.done()) throw new Error("fero: bytes after call 6's row")
  return { value, at }
}

/** The version of the row `key`, or null with no row there. */
export const placeOf = (room: Room, key: string): Parts | null => {
  const r = room.byKey(key)
  r?.varint()
  return r === null ? null : readPosition(r)
}

/** Every row, by its text key: a handler's `get()` on the root. */
export const everyRow = (room: Room): Record<string, unknown> => rowsObject((put) => {
  room.pass((r) => {
    const key = textKeyOf(readSteps(r))
    r.varint()
    readPosition(r)
    put(key, readValue(r))
  })
})

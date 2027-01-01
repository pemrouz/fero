// The events of a tape file (SHAPES 10.4), read a piece at a time, so a file of any length costs
// little memory. A file only grows while its server runs, and a later walk goes on where one ended.
import fs from 'node:fs'
import { Reader } from '../client/src/codec/num.ts'
import { FILE_HEAD, readHead } from './disk.ts'

const TAPE_KIND = 3, TAPE_VERSION = 4
/** What stood as a file began: first in each of a start's files but its first, and no event of its life. */
export const STOOD = 31
/** How much is read at once of a file that is walked, and of one of which an event or two are. */
const PIECE = 1 << 20
export const FEW = 1 << 12
const NEARBY = 1 << 16, PIECES = 4

/** One event: its kind and its body, a view into the piece; and where it is in the file, its end past it. */
export interface Event { readonly kind: number, readonly body: Uint8Array, readonly at: number, readonly end: number }

const open = (file: string): number | null => {
  try {
    return fs.openSync(file, 'r')
  } catch (e) {
    // The oldest go as the newest are made.
    if ((e as NodeJS.ErrnoException).code === 'ENOENT') return null
    throw e
  }
}

/** Whether the file is there and has its head, which must be a tape's. */
export const isTape = (file: string): boolean => {
  const fd = open(file), b = new Uint8Array(FILE_HEAD)
  if (fd === null) return false
  const n = fs.readSync(fd, b, 0, FILE_HEAD, 0)
  fs.closeSync(fd)
  if (n === FILE_HEAD) readHead(new Reader(b), TAPE_KIND, TAPE_VERSION, file)
  return n === FILE_HEAD
}

/** Each whole event of `b`'s first `n` bytes, which are at `at` in their file. Returns where the first that is not whole begins. */
export function* eventsIn(b: Uint8Array, n = b.length, at = 0): Generator<Event, number> {
  for (let from = 0; ;) {
    // An event is its kind, its length and its body.
    let [i, len, scale, x] = [from + 1, 0, 1, 0x80]
    while (i < n && x >= 0x80) {
      x = b[i++] as number
      len += (x & 0x7f) * scale
      scale *= 128
    }
    if (x >= 0x80 || i + len > n) return from
    yield { kind: b[from] as number, body: b.subarray(i, i + len), at: at + from, end: at + i + len }
    from = i + len
  }
}

/** What stood as a file began: how often the main thread had crossed the line, and the events from before that still held. */
export const stoodOf = (body: Uint8Array): { readonly trips: number, readonly events: Iterable<Event> } => {
  const r = new Reader(body), trips = r.varint()
  return { trips, events: eventsIn(body.subarray(r.at)) }
}

/** Each whole event of `file` from byte `at` on. One not whole yet ends the walk. */
export function* eventsOf(file: string, at = FILE_HEAD, piece = PIECE): Generator<Event> {
  const fd = open(file)
  if (fd === null) return
  try {
    for (let size = piece; ;) {
      const b = new Uint8Array(size), n = fs.readSync(fd, b, 0, size, at), from = yield* eventsIn(b, n, at)
      at += from
      if (n < size) return
      // A whole piece with no end of an event in it: the event is longer.
      if (from === 0) size *= 4
    }
  } finally {
    fs.closeSync(fd)
  }
}

/** Single events of one file, which are mostly asked for near one another: the pieces around the last few are kept, since an ask and how it ended lie apart. */
export class Piece {
  readonly #file: string
  #pieces: { readonly at: number, readonly bytes: Uint8Array }[] = []

  constructor(file: string) { this.#file = file }

  /** The event at byte `at`; null for one that is not whole, or a file that is gone. */
  event(at: number): Event | null {
    const whole = (p: { readonly at: number, readonly bytes: Uint8Array }): Event | null => {
      const from = at - p.at
      if (from < 0 || from >= p.bytes.length) return null
      const { value } = eventsIn(p.bytes.subarray(from), p.bytes.length - from, at).next()
      return typeof value === 'object' ? value : null
    }
    for (const p of this.#pieces) {
      const e = whole(p)
      if (e !== null) return e
    }
    const fd = open(this.#file)
    if (fd === null) return null
    const b = new Uint8Array(NEARBY), start = Math.max(FILE_HEAD, at - NEARBY / 4)
    const piece = { at: start, bytes: b.subarray(0, fs.readSync(fd, b, 0, NEARBY, start)) }
    fs.closeSync(fd)
    this.#pieces = [piece, ...this.#pieces.slice(0, PIECES - 1)]
    const e = whole(piece)
    if (e !== null) return e
    // Longer than a piece, or not whole yet.
    for (const e of eventsOf(this.#file, at)) return e
    return null
  }
}

/** As `eventsOf`, with the events that stood as the file began first, each at the place of them all. */
export function* eventsSince(file: string, at = FILE_HEAD, piece = PIECE): Generator<Event> {
  for (const e of eventsOf(file, at, piece)) {
    if (e.kind !== STOOD) yield e
    else for (const { kind, body } of stoodOf(e.body).events) yield { ...e, kind, body }
  }
}

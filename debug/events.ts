// The events of a tape file (SHAPES 10.4), read a piece at a time, so a file of any length costs
// little memory. A file only grows while its server runs, and a later walk goes on where one ended.
import fs from 'node:fs'
import { Reader } from '../client/src/codec/num.ts'
import { FILE_HEAD, readHead } from './disk.ts'

const TAPE_KIND = 3, TAPE_VERSION = 4
/** How much is read at once of a file that is walked, and of one of which an event or two are. */
const PIECE = 1 << 20
export const FEW = 1 << 12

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

/** Each whole event of `file` from byte `at` on. One not whole yet ends the walk. */
export function* eventsOf(file: string, at = FILE_HEAD, piece = PIECE): Generator<Event> {
  const fd = open(file)
  if (fd === null) return
  try {
    for (let size = piece; ;) {
      const b = new Uint8Array(size), n = fs.readSync(fd, b, 0, size, at)
      let from = 0
      for (;;) {
        // An event is its kind, its length and its body.
        let [i, len, scale, x] = [from + 1, 0, 1, 0x80]
        while (i < n && x >= 0x80) {
          x = b[i++] as number
          len += (x & 0x7f) * scale
          scale *= 128
        }
        if (x >= 0x80 || i + len > n) break
        yield { kind: b[from] as number, body: b.subarray(i, i + len), at: at + from, end: at + i + len }
        from = i + len
      }
      at += from
      if (n < size) return
      // A whole piece with no end of an event in it: the event is longer.
      if (from === 0) size *= 4
    }
  } finally {
    fs.closeSync(fd)
  }
}

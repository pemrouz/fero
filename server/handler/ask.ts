// What a handler hands down and hears (SHAPES 10.2), the twin of wire's `step.rs`, held to its
// golden files by `test/ask.test.ts`: a root call's end, an entry of call 1; a step's questions, one
// after another in call 10's buffer (spec/STEPS.md 1); and the numbers of what the kernel says to each.
//
// A question:
//
//   1  flags      u8: bit 0 the step's end, else a look; bit 1 the first of its try; bit 2 it goes
//                 behind the question before it
//   2  link, ask  a u32, then a varint: the call it is of
//   3  end        only with bit 0: a code u8, 0 for a return value; then the value, or the reason
//   4  writes     a varint count, then each write: all the step made so far, in order; none beside a code
//   5  reads      only without bit 0: a varint count, then each a u8, 0 for a row, 1 for a partition's
//                 room and 2 for a place in a row, its row key, and with 2 its path, of a step or more
//
// It writes what it is given, legal or not: the kernel's strict read is the check.
import type { Writer } from '../../client/src/codec/num.ts'
import { type Step, putSteps } from '../../client/src/codec/change.ts'
import { type SlotAt, putSlots } from '../../client/src/codec/cursor.ts'
import type { Ended } from './end.ts'

/** A call: the link it came up with, and its number there. */
export interface Of { readonly link: number, readonly ask: number }

/** Appends a root call's end, `places` where its run's asks wrote, or null (spec/METHODS.md pick 20). */
export const putRootEnd = (w: Writer, { link, ask }: Of, { code, value }: Ended, places: readonly SlotAt[] | null): void => {
  w.u32(link)
  w.varint(ask)
  w.u8(code)
  w.raw(value)
  w.u8(places === null ? 0 : 1)
  if (places !== null) putSlots(w, places, true)
}

const END = 1, FIRST = 2, BEHIND = 4

/** One read of a look: a row, a place in it where `path` has a step, or every row of a partition's room. */
export interface Look { readonly room: boolean, readonly key: readonly Step[], readonly path: readonly Step[] }

/** One question: its call, whether it is its try's first and goes behind the one before it, and its end or, for a look, null. */
export interface Question extends Of { readonly first: boolean, readonly behind: boolean, readonly end: Ended | null }

/** Appends a question: `writes` each a write's item as a client encodes it once, `reads` a look's. */
export const putQuestion = (w: Writer, q: Question, writes: readonly Uint8Array[], reads: readonly Look[]): void => {
  w.u8((q.end === null ? 0 : END) | (q.first ? FIRST : 0) | (q.behind ? BEHIND : 0))
  w.u32(q.link)
  w.varint(q.ask)
  if (q.end !== null) {
    w.u8(q.end.code)
    w.raw(q.end.value)
  }
  w.varint(writes.length)
  for (const b of writes) w.raw(b)
  if (q.end !== null) return
  w.varint(reads.length)
  for (const { room, key, path } of reads) {
    w.u8(room ? 1 : path.length > 0 ? 2 : 0)
    putSteps(w, key)
    if (path.length > 0) putSteps(w, path)
  }
}

/** What the kernel says to a question. */
export const SAID = { stands: 0, refused: 1, clash: 2, skipped: 3, late: 4, short: 5 } as const

/** A row a look read: none there; its version and its value; or its value alone, the step's own write. A place's value has how many steps of its path are left before it. */
export const READ = { gone: 0, row: 1, wrote: 2 } as const

/** The bytes what is said to an end always fits in: these a question, and these more for each of its writes. */
export const SAID_ROOM = 32
export const RESULT_ROOM = 9

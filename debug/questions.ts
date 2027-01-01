// What a call on a row asked its leader (SHAPES 10.2, call 10; spec/STEPS.md): each question with
// every write its try had made, and its reads or its end. They are inputs, so they are on that
// server's recording whole. And what the kernel said to each, which is not. The reader is the twin of
// server/handler/ask.ts, which writes them, and as strict as Node's.
import { type AskWrite, readAskWrite } from '../client/src/codec/ask.ts'
import { type Step, putSteps, readSteps } from '../client/src/codec/change.ts'
import { codeName } from '../client/src/codec/code.ts'
import { Reader, type Writer } from '../client/src/codec/num.ts'
import { putValue, readValue } from '../client/src/codec/value.ts'
import { type Parts, putPosition, readPosition } from '../client/src/codec/version.ts'
import { type Look, type Of, READ, SAID } from '../server/handler/ask.ts'

/** How a try ended: its code, 0 for a return, and the value it returned or the reason. */
export interface Ending { readonly code: number, readonly value: unknown }

/** A question, read. */
export interface Question extends Of {
  /** Whether it is its try's first, and whether it goes behind the one before it. */
  readonly first: boolean
  readonly behind: boolean
  /** Null for a look. */
  readonly end: Ending | null
  readonly writes: readonly AskWrite[]
  readonly reads: readonly Look[]
}

const many = <T>(r: Reader, one: () => T): T[] => Array.from({ length: r.varint() }, one)

const readLook = (r: Reader): Look => {
  const form = r.u8()
  if (form > 2) throw new Error(`a read of form ${form} (BadHand)`)
  const key = readSteps(r), path = form === 2 ? readSteps(r) : []
  if (key.length === 0 || form === 2 && path.length === 0) throw new Error('a read of a key or a place of no step (BadHand)')
  return { room: form === 1, key, path }
}

export const readQuestion = (r: Reader): Question => {
  const flags = r.u8()
  if (flags > 7) throw new Error(`a question of flags ${flags} (BadHand)`)
  const link = r.u32(), ask = r.varint()
  const end = (flags & 1) === 0 ? null : { code: r.u8(), value: readValue(r) }
  if (end !== null && end.code !== 0 && codeName(end.code) === null) throw new Error(`an end of code ${end.code}, which SHAPES 11.7 does not name (BadHand)`)
  const writes = many(r, () => readAskWrite(r))
  if (writes.some((w) => w.marked === true)) throw new Error('a step\'s write that is marked (BadMark)')
  if (writes.some((w) => w.tie === true)) throw new Error('a step\'s write that is tied to a session (BadKind)')
  if (writes.length > 0 && end !== null && end.code !== 0) throw new Error(`a write beside a refusal of code ${end.code} (BadHand)`)
  return { link, ask, first: (flags & 2) !== 0, behind: (flags & 4) !== 0, end, writes, reads: end !== null ? [] : many(r, () => readLook(r)) }
}

/** The questions from here to `r`'s end. */
export const readQuestions = (r: Reader): Question[] => {
  const out: Question[] = []
  while (!r.done()) out.push(readQuestion(r))
  return out
}

/** The questions of one call 10, past its resource's number, the group and its buffer's size. */
export const questionsOf = (r: Reader): Question[] => {
  r.varint()
  r.u16()
  r.varint()
  return readQuestions(r)
}

/** A row a look read: null for none there; its version, null where the try itself wrote it; and its value, or what the steps of the path before the last `left` reach in it. */
export type RowRead = { readonly at: Parts | null, readonly left: number, readonly value: unknown } | null

/** What the kernel said to a question: that it stands, with each write's result and each read's rows; or why not. */
export type Said =
  | { readonly said: 'stands', readonly results: readonly unknown[], readonly rows: readonly (RowRead | readonly (readonly [readonly Step[], RowRead])[])[] }
  | { readonly said: 'refused', readonly write: number, readonly code: number, readonly current: Parts | null }
  | { readonly said: 'short', readonly room: number }
  | { readonly said: 'clash' | 'skipped' | 'late' }

const readRow = (r: Reader, path: readonly Step[]): RowRead => {
  const kind = r.u8()
  if (kind > READ.wrote) throw new Error(`a row read of kind ${kind}`)
  if (kind === READ.gone) return null
  const at = kind === READ.row ? readPosition(r) : null, left = path.length > 0 ? r.varint() : 0
  if (left > path.length) throw new Error('more steps left than the path has')
  return { at, left, value: readValue(r) }
}

const readOne = (r: Reader, q: Question): Said => {
  const what = r.u8()
  switch (what) {
    case SAID.stands: return {
      said: 'stands', results: q.writes.map(() => readValue(r)),
      rows: q.reads.map(({ room, path }) => (room ? many(r, () => [readSteps(r), readRow(r, [])] as const) : readRow(r, path))),
    }
    case SAID.refused: return { said: 'refused', write: r.varint(), code: r.u8(), current: r.u8() === 0 ? null : readPosition(r) }
    case SAID.short: return { said: 'short', room: r.varint() }
    case SAID.clash: return { said: 'clash' }
    case SAID.skipped: return { said: 'skipped' }
    case SAID.late: return { said: 'late' }
    default: throw new Error(`${what} said to a question`)
  }
}

/** What was said to each of `asked`, the whole of `b`. */
export const readSaid = (b: Uint8Array, asked: readonly Question[]): Said[] => {
  const r = new Reader(b), out = asked.map((q) => readOne(r, q))
  if (!r.done()) throw new Error(`bytes after what was said to ${asked.length} questions`)
  return out
}

const putRow = (w: Writer, row: RowRead, path: readonly Step[]): void => {
  w.u8(row === null ? READ.gone : row.at === null ? READ.wrote : READ.row)
  if (row === null) return
  if (row.at !== null) putPosition(w, row.at.epoch, row.at.seq)
  if (path.length > 0) w.varint(row.left)
  putValue(w, row.value)
}

/** Appends what was said to `q`. */
export const putSaid = (w: Writer, s: Said, q: Question): void => {
  w.u8(SAID[s.said])
  if (s.said === 'short') w.varint(s.room)
  if (s.said === 'refused') {
    w.varint(s.write)
    w.u8(s.code)
    w.u8(s.current === null ? 0 : 1)
    if (s.current !== null) putPosition(w, s.current.epoch, s.current.seq)
  }
  if (s.said !== 'stands') return
  for (const x of s.results) putValue(w, x)
  for (const [i, rows] of s.rows.entries()) {
    if (!Array.isArray(rows)) {
      putRow(w, rows as RowRead, (q.reads[i] as Look).path)
      continue
    }
    w.varint(rows.length)
    for (const [key, row] of rows as readonly (readonly [readonly Step[], RowRead])[]) {
      putSteps(w, key)
      putRow(w, row, [])
    }
  }
}

// A change (SHAPES 5.1): what one write does to one row. The twin of wire's change.rs. The same
// bytes ride in an ask (SHAPES 7.5 field 14) and in a record (5.2 field 11).
//
// | # | Field | Bytes |
// |---|---|---|
// | 1 | type | not here: bits 0 to 1 of the kind byte before the change (0 update, 1 insert, 2 remove) |
// | 2 | key | two lists: the row key's steps, then the field path's, each a varint count and its steps |
// | 3 | at | one step, when the kind byte's bit 5 says so |
// | 4 | value | as SHAPES 4; absent on a remove |
//
// A step is a u8 tag, then its payload: tag 1 a text, tag 2 a number as a varint. Here a text
// step is a string and a number step is a number. The row key is the partition, then the row
// at depth 2, or the row alone at depth 1 (record-key.1). The field path is empty for the
// whole row.
//
// **Read** strictly, by wire's names, leaving the reader where it was: a step tag other than 1
// or 2 (BadStep); a number step at or past 2^53 (StepTooBig), in either list and in `at`; a
// row key with no step (EmptyKey); change type 3 (MustUnderstand); and a varint, text or value
// that does not read.
//
// **Written** only when it reads back the same: the writer refuses what the read refuses, so
// the client never sends bytes the leader must refuse. A number step must be a whole number
// from 0 below 2^53 (StepTooBig past it, Unencodable for a negative or a fraction); a text
// step must be text (NotUtf8 for a lone surrogate); the row key must have a step (EmptyKey).
import { Reader, Writer, Refused, SAFE_END } from './num.ts'
import { readText, putText } from './text.ts'
import { readValue, putValue } from './value.ts'

/** One step of a key: a text or a whole number below 2^53. */
export type Step = string | number

/** A change's type (field 1), the low two bits of a kind byte. */
export type ChangeType = 'update' | 'insert' | 'remove'

/** A change. `value` is what is set; a remove has none, and its `value` is undefined. */
export interface Change {
  type: ChangeType
  rows: Step[]
  path: Step[]
  at: Step | null
  value: unknown
}

export const STEP_TEXT = 1
export const STEP_NUMBER = 2

/** Kind byte bit 5: `at` follows in the change. */
export const HAS_AT = 0x20
/** Kind byte bit 6: a mark follows (from the deriver's marks; the client reads none yet). */
export const HAS_MARK = 0x40
/** Kind byte bit 7: more flags follow. */
export const HAS_MORE = 0x80

const TYPES: readonly ChangeType[] = ['update', 'insert', 'remove']

/** The code of a change type, 0 to 2. */
export const typeCode = (t: ChangeType): number => t === 'update' ? 0 : t === 'insert' ? 1 : 2

/** The type in a kind byte's low two bits. Code 3, the one free code, must be understood. */
export const typeOf = (kind: number): ChangeType => {
  const t = TYPES[kind & 3]
  if (t === undefined) throw new Refused('MustUnderstand', 'change type 3')
  return t
}

/** The kind byte's change bits for `c`: its type, and bit 5 when `at` follows. */
export const changeBits = (c: Change): number => typeCode(c.type) | (c.at === null ? 0 : HAS_AT)

/** One step: its tag, then a text or a varint. */
export const putStep = (w: Writer, s: Step): void => {
  if (typeof s === 'string') {
    w.u8(STEP_TEXT)
    putText(w, s)
    return
  }
  if (typeof s !== 'number' || !Number.isInteger(s) || s < 0) throw new Refused('Unencodable', `a step of ${String(s)}`)
  if (s >= SAFE_END) throw new Refused('StepTooBig')
  w.u8(STEP_NUMBER)
  w.varint(s)
}

/** One list of steps: its count, then each step. */
export const putSteps = (w: Writer, steps: readonly Step[]): void => {
  w.varint(steps.length)
  for (const s of steps) putStep(w, s)
}

/** A key: the row key's steps, which must name a row, then the field path's. */
export const putKey = (w: Writer, rows: readonly Step[], path: readonly Step[]): void => {
  if (rows.length === 0) throw new Refused('EmptyKey')
  putSteps(w, rows)
  putSteps(w, path)
}

/**
 * A change's bytes (fields 2 to 4): the key, `at` when there is one, the value unless it is a
 * remove. The kind byte, from `changeBits`, is the caller's. A refusal leaves the writer as it
 * was.
 */
export const putChange = (w: Writer, c: Change): void => {
  const n = w.n
  try {
    putKey(w, c.rows, c.path)
    if (c.at !== null) putStep(w, c.at)
    if (c.type !== 'remove') putValue(w, c.value)
  } catch (e) {
    w.n = n
    throw e
  }
}

/** One step, read strictly. */
export const readStep = (r: Reader): Step => {
  const at = r.at
  try {
    switch (r.u8()) {
      case STEP_TEXT: return readText(r)
      case STEP_NUMBER: {
        const n = r.varintOrBig()
        if (n >= SAFE_END) throw new Refused('StepTooBig')
        return n
      }
      default: throw new Refused('BadStep')
    }
  } catch (e) {
    r.at = at
    throw e
  }
}

/** One list of steps: its count, then that many steps. */
export const readSteps = (r: Reader): Step[] => {
  const at = r.at
  try {
    const count = r.varintOrBig()
    const steps: Step[] = []
    // Each step takes two bytes at least, so a count past the bytes left ends in PastEnd.
    for (let i = 0; i < count; i++) steps.push(readStep(r))
    return steps
  } catch (e) {
    r.at = at
    throw e
  }
}

/** A key, its row key never empty, into `out`'s rows and path. */
export const readKey = (r: Reader, out: { rows: Step[], path: Step[] }): void => {
  const at = r.at
  try {
    const rows = readSteps(r)
    if (rows.length === 0) throw new Refused('EmptyKey')
    out.rows = rows
    out.path = readSteps(r)
  } catch (e) {
    r.at = at
    throw e
  }
}

/** A change of type `type`, with `at` when the kind byte said so: fields 2 to 4. */
export const readChange = (r: Reader, type: ChangeType, hasAt: boolean): Change => {
  const at = r.at
  try {
    const c: Change = { type, rows: [], path: [], at: null, value: undefined }
    readKey(r, c)
    if (hasAt) c.at = readStep(r)
    if (type !== 'remove') c.value = readValue(r)
    return c
  } catch (e) {
    r.at = at
    throw e
  }
}

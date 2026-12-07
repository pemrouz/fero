// The flow family (SHAPES 7.6): SUB, SNAP, DELTA and END. The twin of wire's flow.rs.
//
// **SUB**: the sub number (varint), the resource id (id16), the selector kind (u8), the mode
// (u8), the group number (u16), the cursor's slots (3.3 fields 4 to 6, empty for "from now"),
// then the selector's body: for kinds 2 and 3, a partition's key as 5.1's row-key list of exactly
// one step, the partition (`record-key.1`; BadCount for more). No flag in slice 1. Selector kinds
// read here (11.8): 1 the whole resource, 2 one partition's link (since V5-49 item 3) and 3 a
// one-time read; modes 1 `state` and 2 `log`. Kinds 2 and 3 are state mode alone (BadCode in log
// mode): a partition's log read is not built in slice 1. A partition's cursor names its slot
// alone, so it holds one slot at most (BadCursor, checked as the cursor is read, before the key,
// as in wire); whether that slot is the partition's is the server's to check, so a cursor naming
// another slot reads.
//
// **SNAP**, a picture: the sub number, the format (u16, 1), the part in the flags (bit 0 first,
// bit 1 last), the picture's place (3.3 fields 4 to 6, at least one slot) with the last part
// only, the count of rows (u32, so a server can fill it last), then each row: its key (a
// row-key list), its version (a position) and its bytes (`bytes` holding exactly one value). A
// part that is not the last holds a row or more (BadCount); the last may hold none, since its
// place still says where the picture stands.
//
// **DELTA**: the sub number, the slots touched (at least one), the count of runs (varint, at
// least one), then each run: a time step (varint, milliseconds), a count of records (varint)
// and the records, as 5.2, the log's own bytes. A run is one batch and holds a record or more
// (BadCount), since a leader seals no batch of no record (5.3 field 7).
//
// **END**: the sub number, the code (u8): moved (141), expired (104), retry (142), end (143),
// backpressure (72), bad-cursor (105), redeployed (106) or view-too-big (107); where (text) with
// moved; the earliest place still kept (3.3 fields 4 to 6, at least one slot) with expired.
//
// Each reader takes the whole body (Trailing) and refuses by name a code its field does not
// name (BadCode), a row key with no step (EmptyKey), and a DELTA of no run or a run of no record
// (BadCount); the slots
// read as cursor.ts reads them. A DELTA's records are read by record.ts, as a batch's are: a
// record kind or change type a reader must understand and does not stops the read
// (MustUnderstand, `subscribe.42`'s marker), and the caller decides what a subscriber does then
// (11.11 rule 4). The sub number, a run's time step and a record's slot sequence and plain
// numbers are JavaScript numbers, refused UnsafeNumber from 2^53 once every other check of the
// message has passed. Each writer puts a whole message, refuses what the read refuses, puts a
// field only with the code or part that carries it (Unencodable otherwise), and leaves the
// writer as it was.
import { Reader, Writer, Refused, SAFE_END, checkList, checkUint, isWide, varintLen } from './num.ts'
import { readBytes, readText, putText } from './text.ts'
import { readValue, putValue } from './value.ts'
import { type Parts, putPosition, readPosition } from './version.ts'
import { type Step, putSteps, readSteps } from './change.ts'
import { type LogRecord, checkSafe, putRecordLoose, readRecordLoose } from './record.ts'
import { SUB, SNAP, DELTA, END, beginMessage, checkFlags, endMessage } from './frame.ts'
import { type SlotAt, checkId16, putSlots, readId16, readSlots } from './cursor.ts'

/** Selector kind 1: the whole resource. */
export const WHOLE = 1
/** Selector kind 2: one partition (slice 4). */
export const PARTITION = 2
/** Selector kind 3: a one-time read of one partition, in state mode. */
export const ONE_READ = 3
/** Mode 1: `state`, a picture, then changes. */
export const STATE = 1
/** Mode 2: `log`, records from a place. */
export const LOG = 2
/** Picture format 1: rows as key, version and bytes (11.9). */
export const ROWS = 1
/** SNAP's flag bit 0: the picture's first part. */
export const FIRST = 1
/** SNAP's flag bit 1: the picture's last part, which carries its place. */
export const LAST = 2

export const BACKPRESSURE = 72
export const EXPIRED = 104
export const BAD_CURSOR = 105
export const REDEPLOYED = 106
export const VIEW_TOO_BIG = 107
export const MOVED = 141
export const RETRY = 142
export const ENDED = 143

/** The codes an END takes (7.6). */
const END_CODES: readonly number[] = [MOVED, EXPIRED, RETRY, ENDED, BACKPRESSURE, BAD_CURSOR, REDEPLOYED, VIEW_TOO_BIG]

/** A SUB. `cursor` may be empty ("from now"), one slot at most for kind 2; `key` is the partition's, one step, for kinds 2 and 3. */
export interface Sub { sub: number, resource: Uint8Array, selector: number, mode: number, group: number, cursor: SlotAt[], key: Step[] | null }

/** One row of a picture: its key, its version and its value. */
export interface Row { key: Step[], version: Parts, value: unknown }

/** A SNAP: one part of a picture. `place` is given with the last part, and only then. */
export interface Snap { sub: number, first: boolean, last: boolean, place: SlotAt[] | null, rows: Row[] }

/** One run of a DELTA: one batch's records, and its time step in milliseconds. */
export interface Run { timeStep: number, records: LogRecord[] }

/** A DELTA. */
export interface Delta { sub: number, touched: SlotAt[], runs: Run[] }

/** An END. `where` rides with moved, `earliest` with expired, and neither with another code. */
export interface End { sub: number, code: number, where: string | null, earliest: SlotAt[] | null }

/** Refuses a selector or a mode SHAPES does not name for a SUB, or a partition's link or a one-time read in log mode. */
const checkSelector = (selector: number, mode: number): void => {
  if (!(selector === WHOLE || selector === PARTITION || selector === ONE_READ) || !(mode === STATE || mode === LOG) || (selector !== WHOLE && mode !== STATE)) {
    throw new Refused('BadCode', `selector ${selector} in mode ${mode}`)
  }
}

/** A partition's key: one step, the partition (`record-key.1`). No step is EmptyKey, two or more BadCount. */
const readPartitionKey = (r: Reader): Step[] => {
  const key = readRowKey(r)
  if (key.length !== 1) throw new Refused('BadCount', `a partition's key of ${key.length} steps`)
  return key
}

/** A row key's list that names a row: at least one step. */
const readRowKey = (r: Reader): Step[] => {
  const key = readSteps(r)
  if (key.length === 0) throw new Refused('EmptyKey')
  return key
}

const putRowKey = (w: Writer, key: readonly Step[]): void => {
  checkList(key, 'steps')
  if (key.length === 0) throw new Refused('EmptyKey')
  putSteps(w, key)
}

/** Puts a SUB message. A refusal leaves the writer as it was. */
export const putSub = (w: Writer, s: Sub): void => {
  const start = w.n
  try {
    const at = beginMessage(w, SUB, 0)
    const wide = isWide(s.sub, 'sub number')
    w.varint(wide ? 0 : s.sub)
    w.raw(checkId16(s.resource, 'resource id'))
    const selector = checkUint(s.selector, 0xff, 'selector kind')
    const mode = checkUint(s.mode, 0xff, 'mode')
    w.u8(selector)
    w.u8(mode)
    checkSelector(selector, mode)
    w.u16(checkUint(s.group, 0xffff, 'group number'))
    putSlots(w, s.cursor, true)
    // A partition's cursor names the partition's slot alone (SHAPES 7.6 field 6), checked as it is put.
    if (selector === PARTITION && s.cursor.length > 1) throw new Refused('BadCursor', 'a partition\'s cursor of more than one slot')
    if (selector === WHOLE) {
      if (s.key !== null) throw new Refused('Unencodable', 'a key on a whole resource\'s SUB')
    } else {
      if (s.key === null) throw new Refused('Unencodable', `selector ${selector} with no key`)
      putRowKey(w, s.key)
      if (s.key.length !== 1) throw new Refused('BadCount', `a partition's key of ${s.key.length} steps`)
    }
    if (wide) throw new Refused('UnsafeNumber', 'a sub number of 2^53 or more')
    endMessage(w, at)
  } catch (e) {
    w.n = start
    throw e
  }
}

/** A SUB's body, read strictly. It has no flag in slice 1: the frame's walk refused any. */
export const readSub = (body: Uint8Array): Sub => {
  const r = new Reader(body)
  const sub = r.varintOrBig()
  const resource = readId16(r)
  const selector = r.u8()
  const mode = r.u8()
  checkSelector(selector, mode)
  const group = r.u16()
  const cursor = readSlots(r, true)
  // A partition's cursor names the partition's slot alone (SHAPES 7.6 field 6), checked as it is
  // read, before the key, as wire checks it.
  if (selector === PARTITION && cursor.length > 1) throw new Refused('BadCursor', 'a partition\'s cursor of more than one slot')
  const key = selector === WHOLE ? null : readPartitionKey(r)
  if (!r.done()) throw new Refused('Trailing')
  if (!(sub < SAFE_END)) throw new Refused('UnsafeNumber', 'a sub number of 2^53 or more')
  return { sub, resource, selector, mode, group, cursor, key }
}

/** Puts a value as `bytes`: its length, then its bytes. One byte is kept for the length and moved over if it is longer. */
const putValueBytes = (w: Writer, v: unknown): void => {
  const start = w.n
  w.room(1)
  w.n++
  putValue(w, v)
  const len = w.n - start - 1
  const k = varintLen(len)
  if (k > 1) {
    w.room(k - 1)
    w.b.copyWithin(start + k, start + 1, w.n)
    w.n += k - 1
  }
  w.varintAt(start, len)
}

/** Puts a SNAP message: one part of a picture. A refusal leaves the writer as it was. */
export const putSnap = (w: Writer, s: Snap): void => {
  const start = w.n
  try {
    if (typeof s.first !== 'boolean' || typeof s.last !== 'boolean') throw new Refused('Unencodable', 'a part that is not true or false')
    const at = beginMessage(w, SNAP, (s.first ? FIRST : 0) | (s.last ? LAST : 0))
    const wide = isWide(s.sub, 'sub number')
    w.varint(wide ? 0 : s.sub)
    w.u16(ROWS)
    if (s.last) {
      if (s.place === null) throw new Refused('Unencodable', 'a last part with no place')
      putSlots(w, s.place, false)
    } else if (s.place !== null) {
      throw new Refused('Unencodable', 'a place on a part that is not the last')
    }
    checkList(s.rows, 'rows')
    if (s.rows.length === 0 && !s.last) throw new Refused('BadCount', 'a part of no row that is not the last')
    w.u32(checkUint(s.rows.length, 0xffffffff, 'count of rows'))
    for (const row of s.rows) {
      putRowKey(w, row.key)
      putPosition(w, row.version.epoch, row.version.seq)
      putValueBytes(w, row.value)
    }
    if (wide) throw new Refused('UnsafeNumber', 'a sub number of 2^53 or more')
    endMessage(w, at)
  } catch (e) {
    w.n = start
    throw e
  }
}

/** A SNAP's body and flags, read strictly. A row's bytes must hold exactly one value (Trailing). */
export const readSnap = (flags: number, body: Uint8Array): Snap => {
  checkFlags(SNAP, flags)
  const r = new Reader(body)
  const sub = r.varintOrBig()
  if (r.u16() !== ROWS) throw new Refused('BadCode', 'a picture format other than 1')
  const last = (flags & LAST) !== 0
  const place = last ? readSlots(r, false) : null
  const count = r.u32()
  // A part of no row says nothing unless it is the last, whose place says where the picture
  // stands; with or without it, a picture would have two forms.
  if (count === 0 && !last) throw new Refused('BadCount', 'a part of no row that is not the last')
  const rows: Row[] = []
  for (let i = 0; i < count; i++) {
    const key = readRowKey(r)
    const version = readPosition(r)
    const v = new Reader(readBytes(r))
    const value = readValue(v)
    if (!v.done()) throw new Refused('Trailing', 'a row\'s bytes past its value')
    rows.push({ key, version, value })
  }
  if (!r.done()) throw new Refused('Trailing')
  if (!(sub < SAFE_END)) throw new Refused('UnsafeNumber', 'a sub number of 2^53 or more')
  return { sub, first: (flags & FIRST) !== 0, last, place, rows }
}

/** Puts a DELTA message. A refusal leaves the writer as it was. */
export const putDelta = (w: Writer, d: Delta): void => {
  const start = w.n
  try {
    const at = beginMessage(w, DELTA, 0)
    let wide = isWide(d.sub, 'sub number')
    w.varint(wide ? 0 : d.sub)
    putSlots(w, d.touched, false)
    checkList(d.runs, 'runs')
    if (d.runs.length === 0) throw new Refused('BadCount', 'a DELTA of no run')
    w.varint(d.runs.length)
    for (const run of d.runs) {
      const step = isWide(run.timeStep, 'time step')
      wide = wide || step
      w.varint(step ? 0 : run.timeStep)
      checkList(run.records, 'records')
      if (run.records.length === 0) throw new Refused('BadCount', 'a run of no record')
      w.varint(run.records.length)
      // A record's number past 2^53 is refused at the message's end, as the read refuses it.
      for (const rec of run.records) wide = putRecordLoose(w, rec) || wide
    }
    if (wide) throw new Refused('UnsafeNumber', 'a number of 2^53 or more')
    endMessage(w, at)
  } catch (e) {
    w.n = start
    throw e
  }
}

/** A DELTA's body, read strictly. It has no flag: the frame's walk refused any. */
export const readDelta = (body: Uint8Array): Delta => {
  const r = new Reader(body)
  const sub = r.varintOrBig()
  const touched = readSlots(r, false)
  const count = r.varintOrBig()
  if (count === 0) throw new Refused('BadCount', 'a DELTA of no run')
  const runs: Run[] = []
  for (let i = 0; i < count; i++) {
    const timeStep = r.varintOrBig()
    const n = r.varintOrBig()
    // A run is one batch, and a leader seals no batch of no record (5.3 field 7).
    if (n === 0) throw new Refused('BadCount', 'a run of no record')
    const records: LogRecord[] = []
    // Each record takes two bytes at least, so a count past the bytes left ends in PastEnd.
    for (let k = 0; k < n; k++) records.push(readRecordLoose(r))
    runs.push({ timeStep, records })
  }
  if (!r.done()) throw new Refused('Trailing')
  if (!(sub < SAFE_END && runs.every((run) => run.timeStep < SAFE_END))) throw new Refused('UnsafeNumber', 'a number of 2^53 or more')
  for (const run of runs) for (const rec of run.records) checkSafe(rec)
  return { sub, touched, runs }
}

/** Puts an END message. A refusal leaves the writer as it was. */
export const putEnd = (w: Writer, e: End): void => {
  const start = w.n
  try {
    const at = beginMessage(w, END, 0)
    const wide = isWide(e.sub, 'sub number')
    w.varint(wide ? 0 : e.sub)
    const code = checkUint(e.code, 0xff, 'code')
    if (!END_CODES.includes(code)) throw new Refused('BadCode', `an END of code ${code}`)
    w.u8(code)
    if ((code === MOVED) !== (e.where !== null)) throw new Refused('Unencodable', 'where rides with moved, and only with it')
    if (e.where !== null) putText(w, e.where)
    if ((code === EXPIRED) !== (e.earliest !== null)) throw new Refused('Unencodable', 'the earliest place rides with expired, and only with it')
    if (e.earliest !== null) putSlots(w, e.earliest, false)
    if (wide) throw new Refused('UnsafeNumber', 'a sub number of 2^53 or more')
    endMessage(w, at)
  } catch (err) {
    w.n = start
    throw err
  }
}

/** An END's body, read strictly. It has no flag: the frame's walk refused any. */
export const readEnd = (body: Uint8Array): End => {
  const r = new Reader(body)
  const sub = r.varintOrBig()
  const code = r.u8()
  if (!END_CODES.includes(code)) throw new Refused('BadCode', `an END of code ${code}`)
  const where = code === MOVED ? readText(r) : null
  const earliest = code === EXPIRED ? readSlots(r, false) : null
  if (!r.done()) throw new Refused('Trailing')
  if (!(sub < SAFE_END)) throw new Refused('UnsafeNumber', 'a sub number of 2^53 or more')
  return { sub, code, where, earliest }
}

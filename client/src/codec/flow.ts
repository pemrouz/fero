// The flow family (SHAPES 7.6): SUB, SNAP, DELTA, END and CREDIT. The twin of wire's flow.rs.
//
// **SUB**: the sub number (varint), the resource id (id16), the selector kind (u8), the mode
// (u8), the group number (u16), the cursor's slots (3.3 fields 4 to 6, empty for "from now"),
// then the selector's body: for kinds 2 and 3, a partition's key as 5.1's row-key list of exactly
// one step, the partition (`record-key.1`; BadCount for more); for kind 4, a log read's. No flag.
// Selector kinds read here (11.8): 1 the whole resource, 2 one partition's link (since V5-49 item
// 3), 3 a one-time read and 4 a log read over a link; modes 1 `state` and 2 `log`. Kinds 2 and 3
// are state mode alone, kind 4 log mode alone (BadCode otherwise); kind 1 in log mode is the
// reader in a server's own process (spec/LOG.md pick 1). A partition's cursor names its slot
// alone, so it holds one slot at most (BadCursor, checked as the cursor is read, before the key,
// as in wire); whether that slot is the partition's is the server's to check, so a cursor naming
// another slot reads.
//
// **A log read's body** (selector 4): its lens as a key's two lists (5.1), a row key of 0 to 2
// steps (BadCount for more), then a field path, which a row key of none cannot hold (EmptyKey);
// its start, a u8 and what it names: 0 after field 6's place, or now with none there, 1
// 'earliest', 2 a version (a position), 3 a count back of 1 or more (varint; BadCount for 0), 4 a
// time (varint, ms since 1970); then its end, a u8: 0 none, 1 a place drawn as field 6 is, none
// for now, 2 a version, 3 a time. A version or a count back on the root's lens is BadCode, as is
// a code past those, and a place in field 6 beside starts 1, 2 and 4 BadCursor.
//
// **SNAP**, a picture: the sub number, the format (u16, 1), the part in the flags (bit 0 first,
// bit 1 last, bit 2 cut, bit 3 piece), the picture's place (3.3 fields 4 to 6, at least one
// slot) with the last part only, the count of rows (u32, so a server can fill it last), with bit
// 3 the piece that goes on a row cut before (`bytes`, a byte or more: BadLength), then each row:
// its key (a row-key list), its version (a position) and its bytes (`bytes` holding exactly one
// value). With bit 2 and a count of one or more the last row is a cut row's head: its key, its
// version, the row's whole length (varint, at most 64 MiB: TooBig) and its first piece (`bytes`,
// a byte or more and shorter than the whole: BadLength); with bit 2 and no row, the leading piece
// is a middle one. The count counts the rows that begin in the part. A first part with a piece,
// or a last part that ends inside a row, is BadFlags, before the body. A part that is not the
// last holds a row or a piece (BadCount); the last may hold none, since its place still says
// where the picture stands. The checks across parts, that pieces follow a cut and come to its
// whole length exactly, are the joining reader's (picture.ts; SHAPES question 27).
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
// **CREDIT**, the client's pacing of its link (spec/SURFACE.md 5.19 pick 1) or of one log reader
// on it (spec/LOG.md pick 8): the sub number, 0 for the link's, then a count of bytes (varint):
// the first of each is its window, each later one frees bytes. No flag. A server never sends one:
// the client's walk reads it, and the client ends a link that carries one (client.ts).
//
// Each reader takes the whole body (Trailing) and refuses by name a code its field does not
// name (BadCode), a row key with no step (EmptyKey), and a DELTA of no run or a run of no record
// (BadCount); the slots
// read as cursor.ts reads them. A DELTA's records are read by record.ts, as a batch's are: a
// record kind or change type a reader must understand and does not stops the read
// (MustUnderstand, `subscribe.42`'s marker), and the caller decides what a subscriber does then
// (11.11 rule 4). The sub number, a log read's count back and times, a run's time step and a
// record's slot sequence are JavaScript numbers, refused UnsafeNumber from 2^53 once every other check of the
// message has passed. Each writer puts a whole message, refuses what the read refuses, puts a
// field only with the code or part that carries it (Unencodable otherwise), and leaves the
// writer as it was.
import { BACKPRESSURE, BAD_CURSOR, END_CODE, EXPIRED, MOVED, REDEPLOYED, RETRY, VIEW_TOO_BIG } from './code.ts'
import { Reader, Writer, Refused, SAFE_END, checkList, checkUint, isWide, varintLen } from './num.ts'
import { putBytes, readBytes, readText, putText } from './text.ts'
import { readValue, putValue } from './value.ts'
import { type Parts, putPosition, readPosition } from './version.ts'
import { type Step, putSteps, readSteps } from './change.ts'
import { type LogRecord, checkSafe, putRecordLoose, readRecordLoose } from './record.ts'
import { SUB, SNAP, DELTA, END, CREDIT, beginMessage, checkFlags, endMessage } from './frame.ts'
import { type SlotAt, checkId16, putSlots, readId16, readSlots } from './cursor.ts'

/** Selector kind 1: the whole resource. */
export const WHOLE = 1
/** Selector kind 2: one partition (slice 4). */
export const PARTITION = 2
/** Selector kind 3: a one-time read of one partition, in state mode. */
export const ONE_READ = 3
/** Selector kind 4: a log read over a link, in log mode (spec/LOG.md pick 1). */
export const LOG_READ = 4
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
/** SNAP's flag bit 2: the part ends inside a row. */
export const CUT = 4
/** SNAP's flag bit 3: the part begins with the next piece of a row cut before. */
export const PIECE = 8
/** The largest row, in bytes: 64 MiB (SHAPES 1). A cut row's whole length past it does not decode. */
export const ROW_CAP = 2 ** 26

/** The codes an END takes (7.6). */
const END_CODES: readonly number[] = [MOVED, EXPIRED, RETRY, END_CODE, BACKPRESSURE, BAD_CURSOR, REDEPLOYED, VIEW_TOO_BIG]

/**
 * A SUB. `cursor` may be empty ("from now"), one slot at most for kind 2; `key` is the
 * partition's, one step, for kinds 2 and 3; `log` is kind 4's body, and there only.
 */
export interface Sub {
  sub: number, resource: Uint8Array, selector: number, mode: number, group: number, cursor: SlotAt[], key: Step[] | null, log?: LogRead
}

/** Where a log read starts (spec/LOG.md pick 1): after field 6's place (or now), all the log keeps, a version, a count back, a time. */
export type Start = { kind: 'place' } | { kind: 'earliest' } | { kind: 'version', version: Parts } | { kind: 'back', count: number } | { kind: 'time', ms: number }

/** Where a log read ends: nowhere, a place (none for now), after a version, or a time. */
export type Until = { kind: 'never' } | { kind: 'place', place: SlotAt[] } | { kind: 'version', version: Parts } | { kind: 'time', ms: number }

/** A log read's body: its lens's row key (0 to 2 steps) and field path, its start and its end. */
export interface LogRead { rows: Step[], path: Step[], start: Start, end: Until }

/** One row of a picture: its key, its version and its value. */
export interface Row { key: Step[], version: Parts, value: unknown }

/** A cut row's head: its key, its version, its whole length in bytes, and its first piece. */
export interface CutRow { key: Step[], version: Parts, whole: number, piece: Uint8Array }

/**
 * A SNAP: one part of a picture. `place` is given with the last part, and only then. `piece`
 * (flag bit 3) goes on the row cut before. With `cut` (flag bit 2) the part ends inside a row:
 * `head` is that row's head, after `rows`, or null when the part holds a piece alone and the row
 * goes on past it.
 */
export interface Snap {
  sub: number, first: boolean, last: boolean, cut: boolean, place: SlotAt[] | null, piece: Uint8Array | null, rows: Row[], head: CutRow | null
}

/** A SNAP to put: `cut`, `piece` and `head` may be left out for a part of whole rows alone. */
export type SnapOut = Omit<Snap, 'cut' | 'piece' | 'head'> & { cut?: boolean, piece?: Uint8Array | null, head?: CutRow | null }

/** One run of a DELTA: one batch's records, and its time step in milliseconds. */
export interface Run { timeStep: number, records: LogRecord[] }

/** A DELTA. */
export interface Delta { sub: number, touched: SlotAt[], runs: Run[] }

/** An END. `where` rides with moved, `earliest` with expired, and neither with another code. */
export interface End { sub: number, code: number, where: string | null, earliest: SlotAt[] | null }

/** Refuses a selector or a mode SHAPES does not name for a SUB, a partition's link or a one-time read in log mode, or a log read in state mode. */
const checkSelector = (selector: number, mode: number): void => {
  const fits = selector === WHOLE ? mode === STATE || mode === LOG
    : selector === PARTITION || selector === ONE_READ ? mode === STATE
    : selector === LOG_READ && mode === LOG
  if (!fits) throw new Refused('BadCode', `selector ${selector} in mode ${mode}`)
}

/** The start codes, and the end codes, by kind (SHAPES 7.6). */
const START: Record<Start['kind'], number> = { place: 0, earliest: 1, version: 2, back: 3, time: 4 }
const UNTIL: Record<Until['kind'], number> = { never: 0, place: 1, version: 2, time: 3 }

/** Checks a log read's start code against its lens and field 6, in wire's order: BadCode, then BadCursor. */
const checkStart = (code: number, root: boolean, placed: boolean): void => {
  if (code > 4 || (root && (code === 2 || code === 3))) throw new Refused('BadCode', `a log read's start ${code}${root ? ' on the root' : ''}`)
  // A place in field 6 beside a start that names its own would be a second start.
  if (placed && (code === 1 || code === 2 || code === 4)) throw new Refused('BadCursor', `a place beside a log read's start ${code}`)
}

/** Checks a log read's end code against its lens: BadCode for a code past 3, or a version on the root. */
const checkUntil = (code: number, root: boolean): void => {
  if (code > 3 || (root && code === 2)) throw new Refused('BadCode', `a log read's end ${code}${root ? ' on the root' : ''}`)
}

/** A lens names the root, a partition or a row: a row key of 2 steps at most (BadCount). */
const checkRows = (rows: number): void => {
  if (rows > 2) throw new Refused('BadCount', `a lens's row key of ${rows} steps`)
}

/** A field lies inside a row: a field path on the root is EmptyKey. */
const checkPath = (rows: number, path: number): void => {
  if (rows === 0 && path > 0) throw new Refused('EmptyKey', 'a field path on the root')
}

/** A whole number a log read carries, a count back or a time: Unencodable if it is none, and true from 2^53. */
const putWhole = (w: Writer, v: number, what: string): boolean => {
  const wide = isWide(v, what)
  w.varint(wide ? 0 : v)
  return wide
}

/** Puts a log read's body, checked as it is read; gives true if a number in it is 2^53 or more. */
const putLogRead = (w: Writer, l: LogRead, placed: boolean): boolean => {
  if (typeof l !== 'object' || l === null) throw new Refused('Unencodable', 'a log read that is no object')
  checkList(l.rows, 'steps')
  checkList(l.path, 'steps')
  putSteps(w, l.rows)
  checkRows(l.rows.length)
  putSteps(w, l.path)
  checkPath(l.rows.length, l.path.length)
  const root = l.rows.length === 0
  const s = l.start
  const code = START[s?.kind]
  if (code === undefined) throw new Refused('Unencodable', 'a log read\'s start of no kind')
  checkStart(code, root, placed)
  w.u8(code)
  let wide = false
  if (s.kind === 'version') putPosition(w, s.version.epoch, s.version.seq)
  else if (s.kind === 'back') {
    if (s.count === 0) throw new Refused('BadCount', 'a count back of 0')
    wide = putWhole(w, s.count, 'count back')
  } else if (s.kind === 'time') wide = putWhole(w, s.ms, 'time')
  const e = l.end
  const end = UNTIL[e?.kind]
  if (end === undefined) throw new Refused('Unencodable', 'a log read\'s end of no kind')
  checkUntil(end, root)
  w.u8(end)
  if (e.kind === 'place') putSlots(w, e.place, true)
  else if (e.kind === 'version') putPosition(w, e.version.epoch, e.version.seq)
  else if (e.kind === 'time') wide = putWhole(w, e.ms, 'time') || wide
  return wide
}

/** A log read's body, read strictly; `placed` says field 6 holds a slot. */
const readLogRead = (r: Reader, placed: boolean): LogRead => {
  const rows = readSteps(r)
  checkRows(rows.length)
  const path = readSteps(r)
  checkPath(rows.length, path.length)
  const root = rows.length === 0
  const code = r.u8()
  checkStart(code, root, placed)
  let start: Start
  if (code === 0) start = { kind: 'place' }
  else if (code === 1) start = { kind: 'earliest' }
  else if (code === 2) start = { kind: 'version', version: readPosition(r) }
  else if (code === 3) {
    const count = r.varintOrBig()
    if (count === 0) throw new Refused('BadCount', 'a count back of 0')
    start = { kind: 'back', count }
  } else start = { kind: 'time', ms: r.varintOrBig() }
  const end = r.u8()
  checkUntil(end, root)
  const until: Until = end === 0 ? { kind: 'never' }
    : end === 1 ? { kind: 'place', place: readSlots(r, true) }
    : end === 2 ? { kind: 'version', version: readPosition(r) }
    : { kind: 'time', ms: r.varintOrBig() }
  return { rows, path, start, end: until }
}

/** Whether a log read's count back or times reach 2^53. */
const wideLog = (l: LogRead): boolean =>
  ((l.start.kind === 'back' && !(l.start.count < SAFE_END)) || (l.start.kind === 'time' && !(l.start.ms < SAFE_END)) || (l.end.kind === 'time' && !(l.end.ms < SAFE_END)))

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
    let big = false
    if (selector === WHOLE || selector === LOG_READ) {
      if (s.key !== null) throw new Refused('Unencodable', `a key on selector ${selector}'s SUB`)
    } else {
      if (s.key === null) throw new Refused('Unencodable', `selector ${selector} with no key`)
      putRowKey(w, s.key)
      if (s.key.length !== 1) throw new Refused('BadCount', `a partition's key of ${s.key.length} steps`)
    }
    if (selector === LOG_READ) {
      if (s.log == null) throw new Refused('Unencodable', 'a log read with no body')
      big = putLogRead(w, s.log, s.cursor.length > 0)
    } else if (s.log != null) {
      throw new Refused('Unencodable', `a log read's body on selector ${selector}`)
    }
    if (wide || big) throw new Refused('UnsafeNumber', wide ? 'a sub number of 2^53 or more' : 'a count back or a time of 2^53 or more')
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
  const key = selector === PARTITION || selector === ONE_READ ? readPartitionKey(r) : null
  const log = selector === LOG_READ ? readLogRead(r, cursor.length > 0) : null
  if (!r.done()) throw new Refused('Trailing')
  if (!(sub < SAFE_END)) throw new Refused('UnsafeNumber', 'a sub number of 2^53 or more')
  if (log === null) return { sub, resource, selector, mode, group, cursor, key }
  if (wideLog(log)) throw new Refused('UnsafeNumber', 'a count back or a time of 2^53 or more')
  return { sub, resource, selector, mode, group, cursor, key, log }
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
export const putSnap = (w: Writer, s: SnapOut): void => {
  const start = w.n
  const cut = s.cut ?? false
  const piece = s.piece ?? null
  const head = s.head ?? null
  try {
    if (typeof s.first !== 'boolean' || typeof s.last !== 'boolean' || typeof cut !== 'boolean') throw new Refused('Unencodable', 'a part that is not true or false')
    if ((s.first && piece !== null) || (s.last && cut)) throw new Refused('BadFlags', s.last && cut ? 'a last part that ends inside a row' : 'a first part with a piece')
    if (!cut && head !== null) throw new Refused('Unencodable', 'a cut row on a part not flagged cut')
    if (cut && head === null && s.rows.length > 0) throw new Refused('Unencodable', 'a cut part whose last row is whole')
    const at = beginMessage(w, SNAP, (s.first ? FIRST : 0) | (s.last ? LAST : 0) | (cut ? CUT : 0) | (piece !== null ? PIECE : 0))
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
    const count = s.rows.length + (head !== null ? 1 : 0)
    if (count === 0 && !s.last && piece === null) throw new Refused('BadCount', 'a part of no row and no piece that is not the last')
    w.u32(checkUint(count, 0xffffffff, 'count of rows'))
    if (piece !== null) putPiece(w, piece)
    for (const row of s.rows) {
      putRowKey(w, row.key)
      putPosition(w, row.version.epoch, row.version.seq)
      putValueBytes(w, row.value)
    }
    if (head !== null) {
      const h = head
      putRowKey(w, h.key)
      putPosition(w, h.version.epoch, h.version.seq)
      // Any whole number past the cap is TooBig, as the read names it, however large.
      if (checkUint(h.whole, Infinity, 'whole length') > ROW_CAP) throw new Refused('TooBig', 'a row past 64 MiB')
      w.varint(h.whole)
      putPiece(w, h.piece)
      if (h.piece.length >= h.whole) throw new Refused('BadLength', 'a first piece as long as its row or longer')
    }
    if (wide) throw new Refused('UnsafeNumber', 'a sub number of 2^53 or more')
    endMessage(w, at)
  } catch (e) {
    w.n = start
    throw e
  }
}

/** A piece of a cut row: its bytes, a byte or more (BadLength). */
const putPiece = (w: Writer, b: Uint8Array): void => {
  if (!(b instanceof Uint8Array)) throw new Refused('Unencodable', 'a piece that is not bytes')
  if (b.length === 0) throw new Refused('BadLength', 'a piece of no byte')
  putBytes(w, b)
}

/** A cut row's head: its key, version, whole length and first piece, which is not read as a value. */
const readCutRow = (r: Reader): CutRow => {
  const key = readRowKey(r)
  const version = readPosition(r)
  const whole = r.varintOrBig()
  if (whole > ROW_CAP) throw new Refused('TooBig', 'a row past 64 MiB')
  // A piece holds a byte or more, and a row whose first piece holds it whole is no cut row: the
  // whole row's form is its one form. The piece's length says so before its bytes are taken.
  const n = r.varintOrBig()
  if (n === 0 || n >= whole) throw new Refused('BadLength', 'a first piece of no byte, or as long as its row or longer')
  return { key, version, whole, piece: r.take(n) }
}

/**
 * A SNAP's body and flags, read strictly. A row's bytes must hold exactly one value (Trailing);
 * a cut row's first piece and a leading piece are bytes, joined by the reader of the picture.
 */
export const readSnap = (flags: number, body: Uint8Array): Snap => {
  checkFlags(SNAP, flags)
  const first = (flags & FIRST) !== 0
  const last = (flags & LAST) !== 0
  const cut = (flags & CUT) !== 0
  const piece = (flags & PIECE) !== 0
  // No row is cut before the first part, and the last never ends inside one.
  if ((first && piece) || (last && cut)) throw new Refused('BadFlags', last && cut ? 'a last part that ends inside a row' : 'a first part with a piece')
  const r = new Reader(body)
  const sub = r.varintOrBig()
  if (r.u16() !== ROWS) throw new Refused('BadCode', 'a picture format other than 1')
  const place = last ? readSlots(r, false) : null
  const count = r.u32()
  // A part of no row and no piece says nothing unless it is the last, whose place says where the
  // picture stands; with or without it, a picture would have two forms.
  if (count === 0 && !last && !piece) throw new Refused('BadCount', 'a part of no row and no piece that is not the last')
  let lead: Uint8Array | null = null
  if (piece) {
    // Its length says it holds a byte or more before its bytes are taken.
    const n = r.varintOrBig()
    if (n === 0) throw new Refused('BadLength', 'a piece of no byte')
    lead = r.take(n)
  }
  const rows: Row[] = []
  let head: CutRow | null = null
  for (let i = 0; i < count; i++) {
    if (cut && i + 1 === count) {
      head = readCutRow(r)
      break
    }
    const key = readRowKey(r)
    const version = readPosition(r)
    const v = new Reader(readBytes(r))
    const value = readValue(v)
    if (!v.done()) throw new Refused('Trailing', 'a row\'s bytes past its value')
    rows.push({ key, version, value })
  }
  if (!r.done()) throw new Refused('Trailing')
  if (!(sub < SAFE_END)) throw new Refused('UnsafeNumber', 'a sub number of 2^53 or more')
  return { sub, first, last, cut, place, piece: lead, rows, head }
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

/** A CREDIT: the sub number, 0 for the link's, and its count of bytes. */
export interface Credit { sub: number, bytes: number }

/** Puts a CREDIT message: `sub`, 0 for the link's, then `bytes`. A refusal leaves the writer as it was. */
export const putCredit = (w: Writer, sub: number, bytes: number): void => {
  if (isWide(sub, 'sub number') || isWide(bytes, 'count of bytes')) throw new Refused('UnsafeNumber', 'a sub number or a count of bytes of 2^53 or more')
  const at = beginMessage(w, CREDIT, 0)
  w.varint(sub)
  w.varint(bytes)
  endMessage(w, at)
}

/** A CREDIT's body, read strictly: its sub number and count of bytes. It has no flag: the frame's walk refused any. */
export const readCredit = (body: Uint8Array): Credit => {
  const r = new Reader(body)
  const sub = r.varintOrBig()
  const bytes = r.varintOrBig()
  if (!r.done()) throw new Refused('Trailing')
  if (!(sub < SAFE_END && bytes < SAFE_END)) throw new Refused('UnsafeNumber', 'a sub number or a count of bytes of 2^53 or more')
  return { sub, bytes }
}

// The flow family (SHAPES 7.6): SUB, SNAP, DELTA, END and CREDIT. The twin of wire's flow.rs.
//
// **SUB**: the sub number (varint), the resource id (id16), the selector kind (u8), the mode
// (u8), the group number (u16), the cursor's slots (3.3 fields 4 to 6, empty for "from now"),
// then the selector's body: for kinds 2 and 3, a partition's key as 5.1's row-key list of exactly
// one step, the partition (`record-key.1`; BadCount for more); for kind 4, a log read's. Flag bit 0, `fresh`, asks a
// one-time read of the partition's leader, and stands beside kind 3 alone (V5-107). Bit 1: the
// cursor is a place in the group's log (3.3 field 8: an entry, and how many of its records were
// read), as a whole resource's is in state mode, of count 0, and a log read's on the root (V5-110):
// a list of slots there is BadCursor, and bit 1 beside another kind, or kind 1 in log mode, BadFlags.
// Bit 2 asks for the word (V5-116): beside a live link of kind 1 or 2 alone (BadFlags), with a
// place (BadCursor), it has the server send a DELTA of nothing once all past that place has gone.
// Bit 3 makes a log read a past's (spec/PAST.md pick 9): beside kind 4 alone (BadFlags), on a lens of
// one partition (EmptyKey). Its feed begins early enough that the lens's value before the start is
// known, and its end of none is where the start is.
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
// for now, 2 a version, 3 a time, 4 a group's place as field 6 is with bit 1. A version or a count
// back on the root's lens is BadCode, as is a code past those, and a place in field 6 beside starts
// 1, 2 and 4, or a group's beside 3, BadCursor.
//
// **SNAP**, a picture: the sub number, the format (u16, 1), the part in the flags (bit 0 first,
// bit 1 last, bit 2 cut, bit 3 piece), the picture's place (3.3 fields 4 to 6, at least one
// slot) with the last part only, the count of rows (u32, so a server can fill it last), with bit 4,
// the last part's alone, the group's last entry applied (a position) before the slots, which may
// then be none: a whole resource's, whose slots are those something was written to. With bit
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
// **DELTA**: the sub number, the slots touched, the count of runs (varint), one or more of each, or
// none of either, which is the word, then each run: a time step (varint, milliseconds), a count of records (varint)
// and the records, as 5.2, the log's own bytes. A run is one batch and holds a record or more
// (BadCount), since a leader seals no batch of no record (5.3 field 7). With flag bit 0, a whole
// resource's, each run says its entry's index after its count of records: the first whole, a later
// one as the step from the run before, never 0 (BadCount).
//
// **END**: the sub number, the code (u8): moved (141), expired (104), retry (142), end (143),
// backpressure (72), bad-cursor (105), redeployed (106) or view-too-big (107); where (text) with
// moved; the earliest place still kept (3.3 fields 4 to 6, at least one slot) with expired, or with
// flag bit 0, a whole resource's and expired's alone (BadFlags), the last entry gone (a position).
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
import { Reader, Writer, Refused, SAFE_END, checkList, checkUint, isWide } from './num.ts'
import { readBytes, readText, putText } from './text.ts'
import { readValue } from './value.ts'
import { type Parts, putPosition, readPosition } from './version.ts'
import { type Step, putSteps, readSteps } from './change.ts'
import { type LogRecord, checkSafe, readRecordLoose } from './record.ts'
import { SUB, SNAP, DELTA, END, CREDIT, beginMessage, checkFlags, endMessage, message } from './frame.ts'
import { type EntryAt, type SlotAt, checkId16, putPlace, putSlots, readId16, readPlace, readSlots } from './cursor.ts'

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
/** SUB's flag bit 0: a fresh read, of the leader. */
const FRESH = 1
/** SUB's flag bit 2: it asks for the word. */
const WORD = 4
/** SUB's flag bit 3: a log read that is a past's. */
const PAST = 8
/** The flag bits that say an entry of a group's log stands there: a SUB's, a SNAP's, a DELTA's and an END's. */
const SUB_AT = 2, END_AT = 1
export const SNAP_AT = 16, DELTA_AT = 1
/** The largest row, in bytes: 64 MiB (SHAPES 1). A cut row's whole length past it does not decode. */
export const ROW_CAP = 2 ** 26

/** The codes an END takes (7.6). */
const END_CODES: readonly number[] = [MOVED, EXPIRED, RETRY, END_CODE, BACKPRESSURE, BAD_CURSOR, REDEPLOYED, VIEW_TOO_BIG]

/**
 * A SUB. `cursor` may be empty ("from now"), one slot at most for kind 2; `at` stands in its
 * place, for kind 1 in state mode and kind 4; `key` is the partition's, one step, for kinds 2 and
 * 3; `log` is kind 4's body, and there only.
 */
export interface Sub {
  sub: number, resource: Uint8Array, selector: number, mode: number, group: number, cursor: readonly SlotAt[], at?: EntryAt | null, key: Step[] | null, log?: LogRead, fresh?: boolean, word?: boolean, past?: boolean
}

/** Where a log read starts (spec/LOG.md pick 1): after field 6's place (or now), all the log keeps, a version, a count back, a time. */
export type Start = { kind: 'place' } | { kind: 'earliest' } | { kind: 'version', version: Parts } | { kind: 'back', count: number } | { kind: 'time', ms: number }

/** Where a log read ends: nowhere, a place (none for now), a place in the group's log, after a version, or a time. */
export type Until = { kind: 'never' } | { kind: 'place', place: SlotAt[] } | { kind: 'entry', at: EntryAt } | { kind: 'version', version: Parts } | { kind: 'time', ms: number }

/** A log read's body: its lens's row key (0 to 2 steps) and field path, its start and its end. */
export interface LogRead { rows: Step[], path: Step[], start: Start, end: Until }

/** One row of a picture: its key, its version and its value. */
export interface Row { key: Step[], version: Parts, value: unknown }

/** A cut row's head: its key, its version, its whole length in bytes, and its first piece. */
export interface CutRow { key: Step[], version: Parts, whole: number, piece: Uint8Array }

/**
 * A SNAP: one part of a picture. `place` is given with the last part, and only then, `at` with a
 * whole resource's: the group's last entry applied. `piece`
 * (flag bit 3) goes on the row cut before. With `cut` (flag bit 2) the part ends inside a row:
 * `head` is that row's head, after `rows`, or null when the part holds a piece alone and the row
 * goes on past it.
 */
export interface Snap {
  sub: number, first: boolean, last: boolean, cut: boolean, place: SlotAt[] | null, at: EntryAt | null, piece: Uint8Array | null, rows: Row[], head: CutRow | null
}

/** One run of a DELTA: one batch's records, its time step in milliseconds, and on a whole resource's its entry's index, else 0. */
export interface Run { timeStep: number, index: number, records: LogRecord[] }

/** A DELTA; `whole`: a whole resource's, whose runs say their entries. The word has no slot and no run. */
export interface Delta { sub: number, touched: SlotAt[], whole: boolean, runs: Run[] }

/** An END. `where` rides with moved, `earliest` or a whole resource's `at` with expired, and none with another code. */
export interface End { sub: number, code: number, where: string | null, earliest: SlotAt[] | null, at?: EntryAt | null }

/**
 * Refuses a selector or a mode SHAPES does not name for a SUB, a partition's link or a one-time
 * read in log mode, or a log read in state mode; then `fresh`, a place in the group's log
 * (`at`), `word` or `past`, beside a kind that takes none. Gives whether it is a whole resource's live link.
 */
const checkSelector = (selector: number, mode: number, fresh: boolean, at: boolean, word: boolean, past: boolean): boolean => {
  const fits = selector === WHOLE ? mode === STATE || mode === LOG
    : selector === PARTITION || selector === ONE_READ ? mode === STATE
    : selector === LOG_READ && mode === LOG
  if (!fits) throw new Refused('BadCode', `selector ${selector} in mode ${mode}`)
  const whole = selector === WHOLE && mode === STATE
  if ((fresh && selector !== ONE_READ) || (at && !whole && selector !== LOG_READ) || (word && !whole && selector !== PARTITION) || (past && selector !== LOG_READ)) throw new Refused('BadFlags')
  return whole
}

/** Refuses slots on a whole resource's live link, two on a partition's, `word` with no place, and a whole's place inside an entry. */
const checkCursorOf = (selector: number, whole: boolean, slots: number, at: EntryAt | null, word: boolean): void => {
  if ((whole && slots > 0) || (selector === PARTITION && slots > 1)) throw new Refused('BadCursor', whole ? 'a whole resource\'s cursor of slots' : 'a partition\'s cursor of more than one slot')
  if (word && slots === 0 && at === null) throw new Refused('BadCursor', 'the word asked with no place')
  if (whole && at !== null && at.count > 0) throw new Refused('BadCount', 'a whole resource\'s link from inside an entry')
}

/** The start codes, and the end codes, by kind (SHAPES 7.6). */
const START: Record<Start['kind'], number> = { place: 0, earliest: 1, version: 2, back: 3, time: 4 }
const UNTIL: Record<Until['kind'], number> = { never: 0, place: 1, version: 2, time: 3, entry: 4 }

/**
 * Checks a log read's start code against its lens and field 6 (`slots` of them, or `at`, a place in
 * the group's log), in wire's order: BadCode, then BadCursor.
 */
const checkStart = (code: number, root: boolean, slots: number, at: boolean): void => {
  if (code > 4 || (root && (code === 2 || code === 3))) throw new Refused('BadCode', `a log read's start ${code}${root ? ' on the root' : ''}`)
  // A place in field 6 beside a start that names its own would be a second start; a count back
  // starts from a slot's, and the root's is the group's log's alone.
  if (at ? code !== 0 : slots > 0 && (root || code === 1 || code === 2 || code === 4)) throw new Refused('BadCursor', `a place beside a log read's start ${code}`)
}

/** Checks a log read's end code against its lens: BadCode for a code past 4, or a version on the root. */
const checkUntil = (code: number, root: boolean): void => {
  if (code > 4 || (root && code === 2)) throw new Refused('BadCode', `a log read's end ${code}${root ? ' on the root' : ''}`)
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

/** The root's end is a place in the group's log: slots there are BadCursor. */
const checkEnd = (root: boolean, place: readonly SlotAt[]): void => {
  if (root && place.length > 0) throw new Refused('BadCursor', 'an end of slots on the root')
}

/** A past reads one partition: the root's lens is EmptyKey. */
const checkPast = (root: boolean, past: boolean): void => {
  if (root && past) throw new Refused('EmptyKey', 'a past of the root')
}

/** Puts a log read's body, checked as it is read; gives true if a number in it is 2^53 or more. */
const putLogRead = (w: Writer, l: LogRead, slots: number, at: boolean, past: boolean): boolean => {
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
  checkStart(code, root, slots, at)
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
  if (e.kind === 'place') {
    putSlots(w, e.place, true)
    checkEnd(root, e.place)
  } else if (e.kind === 'entry') wide = putPlace(w, e.at) || wide
  else if (e.kind === 'version') putPosition(w, e.version.epoch, e.version.seq)
  else if (e.kind === 'time') wide = putWhole(w, e.ms, 'time') || wide
  checkPast(root, past)
  return wide
}

/** A log read's body, read strictly; `slots` and `at` say what field 6 holds. */
const readLogRead = (r: Reader, slots: number, at: boolean, past: boolean): LogRead => {
  const rows = readSteps(r)
  checkRows(rows.length)
  const path = readSteps(r)
  checkPath(rows.length, path.length)
  const root = rows.length === 0
  const code = r.u8()
  checkStart(code, root, slots, at)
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
    : end === 3 ? { kind: 'time', ms: r.varintOrBig() }
    : { kind: 'entry', at: readPlace(r) }
  if (until.kind === 'place') checkEnd(root, until.place)
  checkPast(root, past)
  return { rows, path, start, end: until }
}

/** Whether a log read's counts or times reach 2^53. */
const wideLog = (l: LogRead): boolean =>
  ((l.start.kind === 'back' && !(l.start.count < SAFE_END)) || (l.start.kind === 'time' && !(l.start.ms < SAFE_END)) || (l.end.kind === 'time' && !(l.end.ms < SAFE_END)) || (l.end.kind === 'entry' && !(l.end.at.count < SAFE_END)))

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

export const putRowKey = (w: Writer, key: readonly Step[]): void => {
  checkList(key, 'steps')
  if (key.length === 0) throw new Refused('EmptyKey')
  putSteps(w, key)
}

/** Puts a SUB message. A refusal leaves the writer as it was. */
export const putSub = (w: Writer, s: Sub): void => message(w, SUB, (s.fresh ? FRESH : 0) | (s.at ? SUB_AT : 0) | (s.word ? WORD : 0) | (s.past ? PAST : 0), () => {
  const wide = isWide(s.sub, 'sub number')
  w.varint(wide ? 0 : s.sub)
  w.raw(checkId16(s.resource, 'resource id'))
  const selector = checkUint(s.selector, 0xff, 'selector kind')
  const mode = checkUint(s.mode, 0xff, 'mode')
  w.u8(selector)
  w.u8(mode)
  const at = s.at ?? null
  const whole = checkSelector(selector, mode, s.fresh === true, at !== null, s.word === true, s.past === true)
  w.u16(checkUint(s.group, 0xffff, 'group number'))
  let big = false
  if (at === null) putSlots(w, s.cursor, true)
  else {
    checkList(s.cursor, 'slots')
    if (s.cursor.length > 0) throw new Refused('Unencodable', 'slots beside a place in the group\'s log')
    big = putPlace(w, at)
  }
  checkCursorOf(selector, whole, s.cursor.length, at, s.word === true)
  if (selector === WHOLE || selector === LOG_READ) {
    if (s.key !== null) throw new Refused('Unencodable', `a key on selector ${selector}'s SUB`)
  } else {
    if (s.key === null) throw new Refused('Unencodable', `selector ${selector} with no key`)
    putRowKey(w, s.key)
    if (s.key.length !== 1) throw new Refused('BadCount', `a partition's key of ${s.key.length} steps`)
  }
  if (selector === LOG_READ) {
    if (s.log == null) throw new Refused('Unencodable', 'a log read with no body')
    big = putLogRead(w, s.log, s.cursor.length, at !== null, s.past === true) || big
  } else if (s.log != null) {
    throw new Refused('Unencodable', `a log read's body on selector ${selector}`)
  }
  if (wide || big) throw new Refused('UnsafeNumber', wide ? 'a sub number of 2^53 or more' : 'a count or a time of 2^53 or more')
})

/** A SUB's flags and body, read strictly. */
export const readSub = (flags: number, body: Uint8Array): Sub => {
  checkFlags(SUB, flags)
  const r = new Reader(body)
  const sub = r.varintOrBig()
  const resource = readId16(r)
  const selector = r.u8()
  const mode = r.u8()
  const fresh = (flags & FRESH) !== 0
  const word = (flags & WORD) !== 0
  const past = (flags & PAST) !== 0
  const whole = checkSelector(selector, mode, fresh, (flags & SUB_AT) !== 0, word, past)
  const group = r.u16()
  const at = flags & SUB_AT ? readPlace(r) : null
  const cursor = at === null ? readSlots(r, true) : []
  // Checked as it is read, before the key, as wire checks it.
  checkCursorOf(selector, whole, cursor.length, at, word)
  const key = selector === PARTITION || selector === ONE_READ ? readPartitionKey(r) : null
  const log = selector === LOG_READ ? readLogRead(r, cursor.length, at !== null, past) : null
  if (!r.done()) throw new Refused('Trailing')
  if (!(sub < SAFE_END)) throw new Refused('UnsafeNumber', 'a sub number of 2^53 or more')
  if ((at !== null && !(at.count < SAFE_END)) || (log !== null && wideLog(log))) throw new Refused('UnsafeNumber', 'a count or a time of 2^53 or more')
  return { sub, resource, selector, mode, group, cursor, key, ...(at === null ? {} : { at }), ...(log === null ? {} : { log }), ...(fresh ? { fresh } : {}), ...(word ? { word } : {}), ...(past ? { past } : {}) }
}

/** An entry of a group's log, read whole: its epoch and index alone. */
const readEntry = (r: Reader): EntryAt => {
  const { epoch, seq } = readPosition(r)
  return { epoch, index: seq, count: 0 }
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
  const placed = (flags & SNAP_AT) !== 0
  // No row is cut before the first part, and the last never ends inside one.
  if ((first && piece) || (last && cut) || (placed && !last)) throw new Refused('BadFlags', last && cut ? 'a last part that ends inside a row' : placed ? 'an entry on a part that is not the last' : 'a first part with a piece')
  const r = new Reader(body)
  const sub = r.varintOrBig()
  if (r.u16() !== ROWS) throw new Refused('BadCode', 'a picture format other than 1')
  const at = placed ? readEntry(r) : null
  const place = last ? readSlots(r, placed) : null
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
  return { sub, first, last, cut, place, at, piece: lead, rows, head }
}

/** A DELTA's flags and body, read strictly. */
export const readDelta = (flags: number, body: Uint8Array): Delta => {
  checkFlags(DELTA, flags)
  const whole = (flags & DELTA_AT) !== 0
  const r = new Reader(body)
  const sub = r.varintOrBig()
  const touched = readSlots(r, true)
  const count = r.varintOrBig()
  // No slot and no run is the word; one without the other is no DELTA.
  if (count > 0 && touched.length === 0) throw new Refused('BadCursor', 'a DELTA of runs that touched no slot')
  if (count === 0 && touched.length > 0) throw new Refused('BadCount', 'a DELTA of no run')
  const runs: Run[] = []
  let index = 0
  for (let i = 0; i < count; i++) {
    const timeStep = r.varintOrBig()
    const n = r.varintOrBig()
    // A run is one batch, and a leader seals no batch of no record (5.3 field 7).
    if (n === 0) throw new Refused('BadCount', 'a run of no record')
    if (whole) {
      // Two runs are two entries, so an index rises; none is 0.
      const step = r.varintOrBig()
      if (step === 0) throw new Refused('BadCount', 'a run at the entry of the one before')
      index += step
    }
    const records: LogRecord[] = []
    // Each record takes two bytes at least, so a count past the bytes left ends in PastEnd.
    for (let k = 0; k < n; k++) records.push(readRecordLoose(r))
    runs.push({ timeStep, index, records })
  }
  if (!r.done()) throw new Refused('Trailing')
  if (!(sub < SAFE_END && index < SAFE_END && runs.every((run) => run.timeStep < SAFE_END))) throw new Refused('UnsafeNumber', 'a number of 2^53 or more')
  for (const run of runs) for (const rec of run.records) checkSafe(rec)
  return { sub, touched, whole, runs }
}

/** Puts an END message. A refusal leaves the writer as it was. */
export const putEnd = (w: Writer, e: End): void => message(w, END, e.at ? END_AT : 0, () => {
  const wide = isWide(e.sub, 'sub number')
  w.varint(wide ? 0 : e.sub)
  const code = checkUint(e.code, 0xff, 'code')
  if (!END_CODES.includes(code)) throw new Refused('BadCode', `an END of code ${code}`)
  w.u8(code)
  if ((code === MOVED) !== (e.where !== null)) throw new Refused('Unencodable', 'where rides with moved, and only with it')
  if (e.where !== null) putText(w, e.where)
  if ((code === EXPIRED) !== (e.earliest !== null || e.at != null) || (e.earliest !== null && e.at != null)) throw new Refused('Unencodable', 'one earliest place rides with expired, and only with it')
  if (e.earliest !== null) putSlots(w, e.earliest, false)
  if (e.at) putPosition(w, e.at.epoch, e.at.index)
  if (wide) throw new Refused('UnsafeNumber', 'a sub number of 2^53 or more')
})

/** An END's flags and body, read strictly. */
export const readEnd = (flags: number, body: Uint8Array): End => {
  checkFlags(END, flags)
  const whole = (flags & END_AT) !== 0
  const r = new Reader(body)
  const sub = r.varintOrBig()
  const code = r.u8()
  if (!END_CODES.includes(code)) throw new Refused('BadCode', `an END of code ${code}`)
  if (whole && code !== EXPIRED) throw new Refused('BadFlags')
  const where = code === MOVED ? readText(r) : null
  const at = whole ? readEntry(r) : null
  const earliest = code === EXPIRED && !whole ? readSlots(r, false) : null
  if (!r.done()) throw new Refused('Trailing')
  if (!(sub < SAFE_END)) throw new Refused('UnsafeNumber', 'a sub number of 2^53 or more')
  return { sub, code, where, earliest, ...(at === null ? {} : { at }) }
}

/** Puts a CREDIT message: `sub`, 0 for the link's, then `bytes`. A refusal leaves the writer as it was. */
export const putCredit = (w: Writer, sub: number, bytes: number): void => {
  if (isWide(sub, 'sub number') || isWide(bytes, 'count of bytes')) throw new Refused('UnsafeNumber', 'a sub number or a count of bytes of 2^53 or more')
  const at = beginMessage(w, CREDIT, 0)
  w.varint(sub)
  w.varint(bytes)
  endMessage(w, at)
}


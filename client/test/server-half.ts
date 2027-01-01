// The server's half of the codec, for tests and the world alone: what the kernel writes and a
// client only reads (a record, a batch, a SNAP, a DELTA, a PING, an ANSWER), and a CREDIT's read. The twins
// of wire's writers, byte for byte, by the shared golden files. No product file imports it
// (wall 1), so no app loads it.
//
// Each writer puts a whole thing and refuses what its read refuses, by the read's names and in its
// order, and a refusal leaves the writer as it was.
//
// **A record**: numbers that say `mark` on a stream without bit 63, or a stream with bit 63 in
// numbers that do not, are BadMark, as is a bare mark on a plain stream (wire's writer puts that
// one without bit 6, and wire's read refuses it as BadKind). A slot sequence, or a number or floor
// given as a JavaScript number, of 2^53 or more is UnsafeNumber only once every other check has
// passed: `putRecordLoose` writes 0 in its place and says so, and a batch or a DELTA refuses at its
// own end, so a later record's fault, or the message's own, is named first.
//
// **A batch**: a term, base or time of 2^53 or more is refused as a record's number is. The 1 MB
// cap is not checked here (SHAPES question 27), nor whether the group, term, offset or time are
// right, which the leader judges.
//
// **An answer** puts a field only with the code or flag that carries it: one given that the bytes
// cannot hold, or missing where they need one, is Unencodable.
import {
  type Answer, type CheckAnswer, HAS_CHECK, HAS_GRANT, HAS_PLACES, HAS_REASON, HAS_RESULT, HAS_VERSION, NO_LEADER_HINT, SKIPPED,
  checkAnswerFlags, hasCurrent, hasHome, hasRetry, hasWhere,
} from '../src/codec/answer.ts'
import { checkStage } from '../src/codec/ask.ts'
import { type Head, CRC_LEN, ENTRY_RECORDS, HEAD } from '../src/codec/batch.ts'
import { type Step, HAS_MARK, HAS_MORE, changeBits, putChange, putSteps, step, whole } from '../src/codec/change.ts'
import { crc32 } from '../src/codec/crc.ts'
import { DONE, isNamed } from '../src/codec/code.ts'
import { type EntryAt, PLACES_MOST, checkId16, putSlots } from '../src/codec/cursor.ts'
import { type CutRow, type Delta, type Run, type Snap, CUT, DELTA_AT, FIRST, LAST, PIECE, ROWS, ROW_CAP, SNAP_AT, putRowKey } from '../src/codec/flow.ts'
import { ANSWER, DELTA, PING, SNAP, beginMessage, endMessage, message } from '../src/codec/frame.ts'
import { type Ping, DRAINING, RETIRING } from '../src/codec/link.ts'
import { Reader, Refused, SAFE_END, Writer, checkList, checkUint, isWide, varintLen } from '../src/codec/num.ts'
import {
  type LogRecord, type Outcome, EXPIRY_KIND, KIND_MARK, KIND_OUTCOME, MORE_EXPIRY, MORE_LOCK, NOT_A_ROOM, OUTCOME_CALL_TAKEN, OUTCOME_NOTHING, OUTCOME_REFUSAL,
  OUTCOME_ROOM_NOTHING, REASONS, SKIPPED_BITS, checkMoreFields, checkSafe, isMarkStream, readRecordLoose,
} from '../src/codec/record.ts'
import { SLOTS } from '../src/codec/slot.ts'
import { putBytes, putText, readText } from '../src/codec/text.ts'
import { putValue } from '../src/codec/value.ts'
import { type Parts, putPosition, readPosition } from '../src/codec/version.ts'

const U32_MAX = 0xffffffff

// ---- Keys and records ----

/** One step: its tag, then a text or a varint. */
export const putStep = (w: Writer, s: Step): void => whole(w, () => step(w, s))

/** A key: the row key's steps, which must name a row, then the field path's. */
export const putKey = (w: Writer, rows: readonly Step[], path: readonly Step[]): void => {
  checkList(rows, 'steps')
  if (rows.length === 0) throw new Refused('EmptyKey')
  whole(w, () => { putSteps(w, rows); putSteps(w, path) })
}

/** An outcome's field 11: the row's key with no field path, then the outcome. */
export const putOutcome = (w: Writer, rows: readonly Step[], o: Outcome): void => {
  if (rows.length === 0) throw new Refused('EmptyKey')
  const n = w.n
  try {
    putSteps(w, rows)
    w.varint(0)
    switch (o.kind) {
      case 'refusal':
        if (!(Number.isInteger(o.code) && o.code >= 1 && o.code <= 255)) throw new Refused('BadOutcome', `refusal code ${o.code}`)
        w.u8(OUTCOME_REFUSAL)
        w.u8(o.code)
        return
      case 'nothing':
        if (o.room === true && rows.length !== 1) throw new Refused('BadOutcome', NOT_A_ROOM)
        w.u8(o.room === true ? OUTCOME_ROOM_NOTHING : OUTCOME_NOTHING)
        return
      case 'call-taken': w.u8(OUTCOME_CALL_TAKEN); return
      default: throw new Refused('BadOutcome')
    }
  } catch (e) {
    w.n = n
    throw e
  }
}

/** Checks more-flags bytes: at least one, each but the last with bit 7 set, the last not 0. */
const checkMore = (more: Uint8Array): void => {
  const n = more.length
  for (let i = 0; i < n; i++) {
    const b = more[i] as number
    const last = i === n - 1
    if (last ? b & HAS_MORE : !(b & HAS_MORE)) throw new Refused('Unencodable', 'more flags that do not end at their last byte')
    if (last && b === 0) throw new Refused('EmptyFlags')
  }
}

/** A bare mark's output slot: a whole number below 4,096. */
const checkSlot = (slot: number): void => {
  if (!(Number.isInteger(slot) && slot >= 0)) throw new Refused('Unencodable', `an output slot of ${slot}`)
  if (slot >= SLOTS) throw new Refused('BadSlot')
}

/** A number or floor kept as a bigint: from 0 below 2^64. */
const checkMarkNumber = (v: bigint, what: string): void => {
  if (!(typeof v === 'bigint' && v >= 0n && v < 1n << 64n)) throw new Refused('Unencodable', `a mark's ${what} of ${String(v)}`)
}

/** Puts a plain stream's number or floor, a bigint as it is. Gives true, and puts 0, for a number of 2^53 or more. */
const putPlain = (w: Writer, v: number | bigint, what: string): boolean => {
  if (typeof v === 'bigint') {
    checkMarkNumber(v, what)
    w.varintBig(v)
    return false
  }
  const wide = isWide(v, what)
  w.varint(wide ? 0 : v)
  return wide
}

/**
 * Puts a record whole, its length first, as putRecord does, but for a slot sequence, or a plain
 * stream's number or floor given as a number, of 2^53 or more: it writes 0 in its place and gives true, for its
 * caller to refuse UnsafeNumber once the caller's own checks pass. A refusal leaves the writer
 * as it was; so does the caller's, which drops these bytes.
 */
export const putRecordLoose = (w: Writer, rec: LogRecord): boolean => {
  const start = w.n
  try {
    const body = rec.body
    let kind: number
    let reason = 0
    if (rec.reason !== undefined) {
      // An expiry: the remove of a whole row, on a plain stream, with no more flags.
      reason = REASONS.indexOf(rec.reason) + 1
      if (reason === 0) throw new Refused('BadOutcome', `a reason of ${String(rec.reason)}`)
      if (body.kind !== 'change' || body.change.type !== 'remove' || body.change.at !== null || body.numbers.mark === true || rec.more.length > 0) throw new Refused('BadKind', 'an expiry that is not the remove of a row')
      if (body.change.path.length !== 0) throw new Refused('BadOutcome', 'an expiry with a field path')
      kind = EXPIRY_KIND
    } else if (body.kind === 'change') kind = changeBits(body.change)
    else if (body.kind === 'outcome') kind = KIND_OUTCOME << 2
    else if (body.kind === 'mark') kind = KIND_MARK << 2
    else {
      if (body.code !== 5 && body.code !== 6) throw new Refused('MustUnderstand', `record kind ${body.code}`)
      if (!(Number.isInteger(body.bits) && (body.bits & ~SKIPPED_BITS) === 0)) throw new Refused('Unencodable', `kind byte bits ${body.bits}`)
      if ((body.bits & 3) === 3) throw new Refused('MustUnderstand', 'change type 3')
      kind = (body.code << 2) | body.bits
    }
    if (rec.more.length > 0) {
      checkMore(rec.more)
      kind |= HAS_MORE
    }
    if (body.kind !== 'skipped') {
      const nb = body.numbers
      if (!(typeof nb.stream === 'bigint' && nb.stream >= 0n && nb.stream < 1n << 64n)) throw new Refused('Unencodable', `a stream of ${String(nb.stream)}`)
      // Bit 6 from the numbers, which must say what the stream is: a deriver reader's stream
      // marks its records, and only it.
      if (isMarkStream(nb.stream) !== (nb.mark === true)) throw new Refused('BadMark', 'numbers whose mark is not the stream\'s bit 63')
      if (body.kind === 'mark' && nb.mark !== true) throw new Refused('BadMark', 'a bare mark on a stream without bit 63')
      if (nb.mark === true) kind |= HAS_MARK
      if (body.kind === 'mark') checkSlot(body.slot)
    }
    let wide = isWide(rec.seq, 'slot sequence')
    // One byte kept for the length, which is most often one byte; moved over if it is longer.
    w.room(1)
    w.n++
    w.u8(kind)
    w.raw(rec.more)
    w.varint(wide ? 0 : rec.seq)
    if (body.kind !== 'skipped') {
      const nb = body.numbers
      w.u64(nb.stream)
      if (nb.mark === true) {
        checkMarkNumber(nb.number, 'number')
        checkMarkNumber(nb.floor, 'floor')
        w.varintBig(nb.number)
        w.varintBig(nb.floor)
      } else {
        wide = putPlain(w, nb.number, 'number') || wide
        wide = putPlain(w, nb.floor, 'floor') || wide
      }
      if (body.kind === 'change') {
        putChange(w, body.change)
        if (reason !== 0) w.u8(reason)
      } else if (body.kind === 'outcome') putOutcome(w, body.rows, body.outcome)
      else w.u16(body.slot)
    }
    // After the body, where the read checks them.
    checkMoreFields(rec.more, body, rec.tail)
    w.raw(rec.tail)
    const len = w.n - start - 1
    const k = varintLen(len)
    if (k > 1) {
      w.room(k - 1)
      w.b.copyWithin(start + k, start + 1, w.n)
      w.n += k - 1
    }
    w.varintAt(start, len)
    return wide
  } catch (e) {
    w.n = start
    throw e
  }
}

/**
 * Puts a record whole, its length first. A skipped kind writes fields 1 to 4 and its tail. A
 * slot sequence, or a number or floor given as a number, of 2^53 or more is refused UnsafeNumber once the record's
 * other checks pass. A refusal leaves the writer as it was.
 */
export const putRecord = (w: Writer, rec: LogRecord): void => {
  const start = w.n
  if (putRecordLoose(w, rec)) {
    w.n = start
    throw new Refused('UnsafeNumber', 'a slot sequence, number or floor of 2^53 or more')
  }
}

/**
 * Field 15, the length of a row's end, the ttl it came from, when more-flags bit 0 says it
 * follows: last in the tail, after fields 12 and 13. Null when the bit is clear; a record read
 * strictly has it.
 */
export const lengthOf = (rec: LogRecord): number | null => {
  const flags = rec.more.length === 0 ? 0 : rec.more[0] as number
  if ((flags & MORE_EXPIRY) === 0) return null
  try {
    const r = new Reader(rec.tail)
    r.varintOrBig()
    if (flags & MORE_LOCK) {
      readText(r)
      readPosition(r)
    }
    const v = r.varintOrBig()
    return v < SAFE_END ? v : null
  } catch {
    return null
  }
}

/** One record, read strictly. A refused read leaves the reader where it was. */
export const readRecord = (r: Reader): LogRecord => {
  const at = r.at
  const rec = readRecordLoose(r)
  try {
    checkSafe(rec)
  } catch (e) {
    r.at = at
    throw e
  }
  return rec
}

// ---- A batch ----

/** Puts a batch whole: its head, its records and its checksum. A refusal leaves the writer as it was. */
export const putBatch = (w: Writer, head: Head, records: readonly LogRecord[]): void => {
  const start = w.n
  try {
    if (!(head.resource instanceof Uint8Array && head.resource.length === 16)) throw new Refused('Unencodable', 'a resource id that is not 16 bytes')
    if (!(Number.isInteger(head.group) && head.group >= 0 && head.group <= 0xffff)) throw new Refused('Unencodable', `a group of ${head.group}`)
    const term = isWide(head.term, 'term')
    const base = isWide(head.base, 'base offset')
    const time = isWide(head.time, 'writer time')
    let wide = term || base || time
    checkList(records, 'records')
    if (records.length > U32_MAX) throw new Refused('BadLength')
    w.room(HEAD)
    w.n += HEAD
    for (const rec of records) wide = putRecordLoose(w, rec) || wide
    const len = w.n - start + CRC_LEN
    if (len > U32_MAX) throw new Refused('BadLength')
    if (wide) throw new Refused('UnsafeNumber', 'a term, base, time, slot sequence, number or floor of 2^53 or more')
    // The head's room is inside what is written, so these writes grow nothing.
    const end = w.n
    w.n = start
    w.u32(len)
    w.raw(head.resource)
    w.u16(head.group)
    w.u64n(head.term)
    w.u64n(head.base)
    w.u64n(head.time)
    w.u8(ENTRY_RECORDS)
    w.u32(records.length)
    w.n = end
    w.u32(crc32(w.b, start, end))
  } catch (e) {
    w.n = start
    throw e
  }
}

// ---- Messages ----

/** A SNAP to put: `cut`, `piece` and `head` may be left out for a part of whole rows alone. */
export type SnapOut = Omit<Snap, 'cut' | 'piece' | 'head' | 'at'> & { cut?: boolean, piece?: Uint8Array | null, head?: CutRow | null, at?: EntryAt | null }
/** A DELTA as a test writes it: with `whole`, each run says its entry's index. */
export type DeltaOut = Omit<Delta, 'whole' | 'runs'> & { whole?: boolean, runs: (Omit<Run, 'index'> & { index?: number })[] }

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

/** A piece of a cut row: its bytes, a byte or more (BadLength). */
const putPiece = (w: Writer, b: Uint8Array): void => {
  if (!(b instanceof Uint8Array)) throw new Refused('Unencodable', 'a piece that is not bytes')
  if (b.length === 0) throw new Refused('BadLength', 'a piece of no byte')
  putBytes(w, b)
}

/** Puts a SNAP message: one part of a picture. A refusal leaves the writer as it was. */
export const putSnap = (w: Writer, s: SnapOut): void => {
  const start = w.n
  const cut = s.cut ?? false
  const piece = s.piece ?? null
  const head = s.head ?? null
  const entry = s.at ?? null
  try {
    if (typeof s.first !== 'boolean' || typeof s.last !== 'boolean' || typeof cut !== 'boolean') throw new Refused('Unencodable', 'a part that is not true or false')
    if ((s.first && piece !== null) || (s.last && cut)) throw new Refused('BadFlags', s.last && cut ? 'a last part that ends inside a row' : 'a first part with a piece')
    if (entry !== null && !s.last) throw new Refused('BadFlags', 'an entry on a part that is not the last')
    if (!cut && head !== null) throw new Refused('Unencodable', 'a cut row on a part not flagged cut')
    if (cut && head === null && s.rows.length > 0) throw new Refused('Unencodable', 'a cut part whose last row is whole')
    const at = beginMessage(w, SNAP, (s.first ? FIRST : 0) | (s.last ? LAST : 0) | (cut ? CUT : 0) | (piece !== null ? PIECE : 0) | (entry !== null ? SNAP_AT : 0))
    const wide = isWide(s.sub, 'sub number')
    w.varint(wide ? 0 : s.sub)
    w.u16(ROWS)
    if (s.last) {
      if (s.place === null) throw new Refused('Unencodable', 'a last part with no place')
      if (entry !== null) putPosition(w, entry.epoch, entry.index)
      putSlots(w, s.place, entry !== null)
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

/** Puts a DELTA message. A refusal leaves the writer as it was. */
export const putDelta = (w: Writer, d: DeltaOut): void => {
  const start = w.n
  const whole = d.whole === true
  try {
    const at = beginMessage(w, DELTA, whole ? DELTA_AT : 0)
    let wide = isWide(d.sub, 'sub number')
    w.varint(wide ? 0 : d.sub)
    putSlots(w, d.touched, true)
    checkList(d.runs, 'runs')
    // No slot and no run is the word; one without the other is no DELTA.
    if (d.runs.length > 0 && d.touched.length === 0) throw new Refused('BadCursor', 'a DELTA of runs that touched no slot')
    if (d.runs.length === 0 && d.touched.length > 0) throw new Refused('BadCount', 'a DELTA of no run')
    w.varint(d.runs.length)
    let before = 0
    for (const run of d.runs) {
      const step = isWide(run.timeStep, 'time step')
      wide = wide || step
      w.varint(step ? 0 : run.timeStep)
      checkList(run.records, 'records')
      if (run.records.length === 0) throw new Refused('BadCount', 'a run of no record')
      w.varint(run.records.length)
      if (whole) {
        const { index } = run
        if (index === undefined) throw new Refused('Unencodable', 'a whole\'s run with no index')
        if (index <= before) throw new Refused('BadCount', 'a run at the entry of the one before')
        const far = isWide(index, 'index')
        wide = wide || far
        w.varint(far ? 1 : index - before)
        before = index
      }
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

/** A CREDIT: the sub number, 0 for the link's, and its count of bytes. */
export interface Credit { sub: number, bytes: number }

/** A CREDIT's body, read strictly: its sub number and count of bytes. It has no flag: the frame's walk refused any. */
export const readCredit = (body: Uint8Array): Credit => {
  const r = new Reader(body)
  const sub = r.varintOrBig()
  const bytes = r.varintOrBig()
  if (!r.done()) throw new Refused('Trailing')
  if (!(sub < SAFE_END && bytes < SAFE_END)) throw new Refused('UnsafeNumber', 'a sub number or a count of bytes of 2^53 or more')
  return { sub, bytes }
}

/** Puts a PING message. A refusal leaves the writer as it was. */
export const putPing = (w: Writer, p: Ping): void => {
  if (typeof p.draining !== 'boolean' || typeof p.retiring !== 'boolean') throw new Refused('Unencodable', 'a state that is not true or false')
  if (isWide(p.clock, 'clock')) throw new Refused('UnsafeNumber', 'a clock of 2^53 or more')
  const at = beginMessage(w, PING, (p.draining ? DRAINING : 0) | (p.retiring ? RETIRING : 0))
  w.u64n(p.clock)
  endMessage(w, at)
}

// ---- An answer ----

/** Puts a resource check's answer (field 12); gives true when an incarnation is 2^53 or more. */
const putCheckAnswer = (w: Writer, c: CheckAnswer): boolean => {
  w.raw(checkId16(c.resource, 'resource id'))
  w.u8(checkUint(c.version, 0xff, 'protocol version'))
  let wide = isWide(c.incarnation, 'incarnation')
  w.varint(wide ? 0 : c.incarnation)
  checkList(c.layout, 'layout runs')
  w.varint(c.layout.length)
  let next = 0
  let before = -1
  for (const run of c.layout) {
    const first = checkUint(run.first, 0xffff, 'first slot')
    const past = isWide(run.len, 'run length')
    const group = checkUint(run.group, 0xffff, 'group number')
    if (past || first !== next || run.len === 0 || run.len > SLOTS - next) throw new Refused('BadLayout', 'a run that is not where the last ended')
    if (group === before) throw new Refused('BadLayout', 'two touching runs of one group')
    w.u16(first)
    w.varint(run.len)
    w.u16(group)
    w.u32(0)
    before = group
    next += run.len
  }
  if (next !== SLOTS) throw new Refused('BadLayout', 'a layout that does not end at slot 4,096')
  checkList(c.groups, 'groups')
  w.varint(c.groups.length)
  const listed = new Set<number>()
  let last = -1
  for (const g of c.groups) {
    const number = checkUint(g.number, 0xffff, 'group number')
    w.u16(number)
    wide = isWide(g.incarnation, 'incarnation') || wide
    w.varint(wide ? 0 : g.incarnation)
    checkList(g.members, 'members')
    w.varint(g.members.length)
    let peerBefore = -1n
    for (const m of g.members) {
      if (!(typeof m.peer === 'bigint' && m.peer >= 0n && m.peer < 1n << 64n)) throw new Refused('Unencodable', `a peer id of ${String(m.peer)}`)
      w.u64(m.peer)
      w.raw(checkId16(m.id, 'member id'))
      putText(w, m.address)
      if (m.peer <= peerBefore) throw new Refused('BadLayout', 'members that do not rise by peer id')
      peerBefore = m.peer
    }
    const leader = checkUint(g.leader, 0xff, 'leader hint')
    if (leader !== NO_LEADER_HINT && leader >= g.members.length) throw new Refused('BadCode', 'a leader hint past the members')
    w.u8(leader)
    if (number <= last) throw new Refused('BadLayout', 'groups that do not rise')
    last = number
    listed.add(number)
  }
  if (c.layout.some((run) => !listed.has(run.group))) throw new Refused('BadLayout', 'a run whose group is not listed')
  w.u8(c.shape)
  return wide
}

/** Puts an ANSWER message in its one legal form. A refusal leaves the writer as it was. */
export const putAnswer = (w: Writer, a: Answer): void => {
  if (typeof a.skipped !== 'boolean') throw new Refused('Unencodable', `skipped of ${String(a.skipped)}`)
  const grant = a.grant ?? null
  const places = a.places ?? null
  const item = a.item ?? null
  // A reason of no byte is no reason, as the server's writer has it.
  const reason = a.reason === '' ? null : a.reason
  const flags = (a.skipped ? SKIPPED : 0) | (a.check !== null ? HAS_CHECK : 0) | (a.result !== null || item !== null ? HAS_RESULT : 0) | (a.version !== null ? HAS_VERSION : 0)
    | (grant !== null ? HAS_GRANT : 0) | (places !== null ? HAS_PLACES : 0) | (reason !== null ? HAS_REASON : 0)
  message(w, ANSWER, flags, () => {
    let wide = isWide(a.ask, 'ask number')
    w.varint(wide ? 0 : a.ask)
    w.u8(checkStage(a.stage))
    const code = checkUint(a.code, 0xff, 'code')
    if (!isNamed(code)) throw new Refused('BadCode', `code ${code}`)
    w.u8(code)
    checkAnswerFlags(flags, code)
    if (a.version !== null) putPosition(w, a.version.epoch, a.version.seq)
    // A field rides only with the code that carries it, so it arrives as it was given.
    const carried = (has: boolean, v: unknown, what: string): boolean => {
      if (has !== (v !== null)) throw new Refused('Unencodable', has ? `code ${code} with no ${what}` : `a ${what} with code ${code}`)
      return has
    }
    if (carried(hasRetry(code), a.retryAfter, 'retry after')) {
      wide = isWide(a.retryAfter, 'retry after') || wide
      w.varint(wide ? 0 : a.retryAfter as number)
    }
    if (carried(hasWhere(code), a.where, 'where')) putText(w, a.where as string)
    if (carried(hasCurrent(code), a.current, 'current')) putPosition(w, (a.current as Parts).epoch, (a.current as Parts).seq)
    if (reason !== null) putText(w, reason)
    if (carried((flags & HAS_RESULT) !== 0 && code === DONE, a.result, 'result')) putValue(w, a.result!.value)
    if (a.check !== null) wide = putCheckAnswer(w, a.check) || wide
    if (carried(hasHome(code), a.home, 'home incarnation')) {
      wide = isWide(a.home, 'home incarnation') || wide
      w.varint(wide ? 0 : a.home as number)
    }
    if (grant !== null) {
      wide = isWide(grant, 'grant') || wide
      if (grant === 0) throw new Refused('BadCount', 'a grant of 0')
      w.varint(wide ? 0 : grant)
    }
    if (places !== null) putSlots(w, places, true, PLACES_MOST)
    if (carried((flags & HAS_RESULT) !== 0 && code !== DONE, item, 'item')) {
      wide = isWide(item, 'item') || wide
      w.varint(wide ? 0 : item as number)
    }
    if (wide) throw new Refused('UnsafeNumber', 'a number of 2^53 or more')
  })
}

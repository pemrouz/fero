// ANSWER (SHAPES 7.5): a server's answer to one ask. The twin of wire's answer.rs.
//
// | # | Field | Bytes | When |
// |---|---|---|---|
// | 1 | ask number | varint | always |
// | 2 | stage | u8, 0 to 2 (11.6) | always |
// | 3 | code | u8: 0 done, else a refusal code (11.7) | always |
// | 4 | version | a position | flag bit 3 |
// | 5 | skipped | flag bit 0, no byte | |
// | 6 | retry after | varint, milliseconds | code no-leader, moved, retry or 70 to 89 |
// | 7 | where | text | code moved |
// | 8 | current | a position | code conflict or fenced |
// | 9 | reason | text | code rule, invalid, schema or threw |
// | 10 | result | a value | flag bit 2 |
// | 11 | method table version | varint; 0 until slice 4 | always |
// | 12 | resource check answer | see below | flag bit 1 |
//
// The bytes say which fields follow, so a reader needs no memory of the ask. **One legal
// form**: bits 0, 2 and 3 only with code 0; bit 0 with bit 3 clear; bits 2 and 3 not both; bit 1
// never with wrong-cluster (124), since a failed check is answered with it clear. Flags that do
// not fit are refused BadFlags. A refusal code is not checked against 11.7's list, as a
// record's outcome code is not: it decides only which of fields 6 to 9 follow.
//
// **Field 12**, in order: the resource id (id16); the protocol version (u8); the home group's
// incarnation (varint); the method table, a varint count, 0 until slice 4 (NotZero); the layout,
// a varint count of runs, each a first slot (u16), a length (varint), a group number (u16) and
// the slot's version as four zero bytes (NotZero); the groups, a varint count, each a group
// number (u16), an incarnation (varint), a varint count of members, each a peer id (u64, a
// bigint), a member id (id16) and an address (text), then the leader hint, a member index (u8),
// 255 for none. A layout's runs each hold a slot or more, rise, do not overlap and end by slot
// 4,095 (BadLayout); a leader hint is below its group's count of members, or 255 (BadCode).
//
// The ask number, the retry after, the method table version and the incarnations are
// JavaScript numbers, refused UnsafeNumber from 2^53 once every other check has passed. A run's
// length is a JavaScript number too: one past 4,096 is BadLayout already. The writer refuses
// what the read refuses, puts a field only with the code or flag that carries it (a field given
// that the bytes cannot hold, or missing where they need one, is Unencodable), and leaves the
// writer as it was.
import { Reader, Writer, Refused, SAFE_END, checkUint, isWide } from './num.ts'
import { SLOTS } from './slot.ts'
import { readText, putText } from './text.ts'
import { readValue, putValue } from './value.ts'
import { type Parts, putPosition, readPosition } from './version.ts'
import { ANSWER, beginMessage, checkFlags, endMessage } from './frame.ts'
import { checkId16, readId16 } from './cursor.ts'
import { STAGE_MAX } from './ask.ts'

/** Flag bit 0: skipped (field 5). */
export const SKIPPED = 1
/** Flag bit 1: the resource check's answer follows (field 12). */
export const HAS_CHECK = 2
/** Flag bit 2: a result follows (field 10). */
export const HAS_RESULT = 4
/** Flag bit 3: a version follows (field 4). */
export const HAS_VERSION = 8

/** Code 0: done. */
export const DONE = 0
/** wrong-cluster (11.7): a failed resource check. */
export const WRONG_CLUSTER = 124
/** A leader hint that names no member. */
export const NO_LEADER_HINT = 255

/** Whether a code carries field 6, retry after: no-leader, moved, retry and the "not now" codes, 70 to 89. */
export const hasRetry = (code: number): boolean => (code >= 140 && code <= 142) || (code >= 70 && code <= 89)
/** Whether a code carries field 7, where: moved. */
export const hasWhere = (code: number): boolean => code === 141
/** Whether a code carries field 8, current: conflict and fenced. */
export const hasCurrent = (code: number): boolean => code === 50 || code === 51
/** Whether a code carries field 9, reason: rule, invalid, schema and threw. */
export const hasReason = (code: number): boolean => code === 52 || code === 19 || code === 18 || code === 56

/** One run of a layout (field 12, part 5): `len` slots from `first`, held by group `group`. */
export interface LayoutRun { first: number, len: number, group: number }

/** One member of a group (field 12, part 6). The peer id is 8 bytes, a bigint. */
export interface Member { peer: bigint, id: Uint8Array, address: string }

/** One group (field 12, part 6). `leader` is an index into `members`, 255 for none. */
export interface Group { number: number, incarnation: number, members: Member[], leader: number }

/** A resource check's answer (field 12). Its method table is empty until slice 4, so it is not here. */
export interface CheckAnswer { resource: Uint8Array, version: number, incarnation: number, layout: LayoutRun[], groups: Group[] }

/**
 * An ANSWER. A field is null when its code or flag does not carry it. `result` is boxed, since
 * a result may be undefined, a value of its own.
 */
export interface Answer {
  ask: number
  stage: number
  code: number
  version: Parts | null
  skipped: boolean
  retryAfter: number | null
  where: string | null
  current: Parts | null
  reason: string | null
  result: { value: unknown } | null
  methods: number
  check: CheckAnswer | null
}

/** Checks the flags against the code and each other: BadFlags when they do not fit. */
const checkAnswerFlags = (flags: number, code: number): void => {
  if ((code !== DONE && flags & (SKIPPED | HAS_RESULT | HAS_VERSION))
    || (flags & SKIPPED && flags & HAS_VERSION)
    || (flags & HAS_RESULT && flags & HAS_VERSION)
    || (code === WRONG_CLUSTER && flags & HAS_CHECK)) {
    throw new Refused('BadFlags')
  }
}

/** Puts a resource check's answer (field 12); gives true when an incarnation is 2^53 or more. */
const putCheckAnswer = (w: Writer, c: CheckAnswer): boolean => {
  w.raw(checkId16(c.resource, 'resource id'))
  w.u8(checkUint(c.version, 0xff, 'protocol version'))
  let wide = isWide(c.incarnation, 'incarnation')
  w.varint(wide ? 0 : c.incarnation)
  w.varint(0)
  w.varint(c.layout.length)
  let next = 0
  for (const run of c.layout) {
    const first = checkUint(run.first, 0xffff, 'first slot')
    const past = isWide(run.len, 'run length')
    const group = checkUint(run.group, 0xffff, 'group number')
    if (past || run.len === 0 || first < next || first + run.len > SLOTS) throw new Refused('BadLayout')
    w.u16(first)
    w.varint(run.len)
    w.u16(group)
    w.u32(0)
    next = first + run.len
  }
  w.varint(c.groups.length)
  for (const g of c.groups) {
    w.u16(checkUint(g.number, 0xffff, 'group number'))
    wide = isWide(g.incarnation, 'incarnation') || wide
    w.varint(wide ? 0 : g.incarnation)
    w.varint(g.members.length)
    for (const m of g.members) {
      if (!(typeof m.peer === 'bigint' && m.peer >= 0n && m.peer < 1n << 64n)) throw new Refused('Unencodable', `a peer id of ${String(m.peer)}`)
      w.u64(m.peer)
      w.raw(checkId16(m.id, 'member id'))
      putText(w, m.address)
    }
    const leader = checkUint(g.leader, 0xff, 'leader hint')
    if (leader !== NO_LEADER_HINT && leader >= g.members.length) throw new Refused('BadCode', 'a leader hint past the members')
    w.u8(leader)
  }
  return wide
}

/** Puts an ANSWER message in its one legal form. A refusal leaves the writer as it was. */
export const putAnswer = (w: Writer, a: Answer): void => {
  const start = w.n
  try {
    if (typeof a.skipped !== 'boolean') throw new Refused('Unencodable', `skipped of ${String(a.skipped)}`)
    const flags = (a.skipped ? SKIPPED : 0) | (a.check !== null ? HAS_CHECK : 0) | (a.result !== null ? HAS_RESULT : 0) | (a.version !== null ? HAS_VERSION : 0)
    const at = beginMessage(w, ANSWER, flags)
    let wide = isWide(a.ask, 'ask number')
    w.varint(wide ? 0 : a.ask)
    if (checkUint(a.stage, 0xff, 'stage') > STAGE_MAX) throw new Refused('BadCode', `stage ${a.stage}`)
    w.u8(a.stage)
    const code = checkUint(a.code, 0xff, 'code')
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
    if (carried(hasReason(code), a.reason, 'reason')) putText(w, a.reason as string)
    if (a.result !== null) putValue(w, a.result.value)
    wide = isWide(a.methods, 'method table version') || wide
    w.varint(wide ? 0 : a.methods)
    if (a.check !== null) wide = putCheckAnswer(w, a.check) || wide
    if (wide) throw new Refused('UnsafeNumber', 'a number of 2^53 or more')
    endMessage(w, at)
  } catch (e) {
    w.n = start
    throw e
  }
}

/** A resource check's answer (field 12), read strictly; its incarnations are checked by the caller. */
const readCheckAnswer = (r: Reader): CheckAnswer => {
  const resource = readId16(r)
  const version = r.u8()
  const incarnation = r.varintOrBig()
  if (r.varintOrBig() !== 0) throw new Refused('NotZero', 'a method table')
  const runs = r.varintOrBig()
  const layout: LayoutRun[] = []
  let next = 0
  for (let i = 0; i < runs; i++) {
    const first = r.u16()
    const len = r.varintOrBig()
    const group = r.u16()
    if (r.u32() !== 0) throw new Refused('NotZero', 'a slot version')
    // A length past 2^53 reads as Infinity, so its run ends past slot 4,095.
    if (len === 0 || first < next || first + len > SLOTS) throw new Refused('BadLayout')
    next = first + len
    layout.push({ first, len, group })
  }
  const count = r.varintOrBig()
  const groups: Group[] = []
  for (let i = 0; i < count; i++) {
    const number = r.u16()
    const incarnation = r.varintOrBig()
    const n = r.varintOrBig()
    const members: Member[] = []
    for (let k = 0; k < n; k++) {
      const peer = r.u64()
      const id = readId16(r)
      members.push({ peer, id, address: readText(r) })
    }
    const leader = r.u8()
    if (leader !== NO_LEADER_HINT && leader >= n) throw new Refused('BadCode', 'a leader hint past the members')
    groups.push({ number, incarnation, members, leader })
  }
  return { resource, version, incarnation, layout, groups }
}

/** An ANSWER's body and flags, read strictly, in its one legal form. */
export const readAnswer = (flags: number, body: Uint8Array): Answer => {
  checkFlags(ANSWER, flags)
  const r = new Reader(body)
  const ask = r.varintOrBig()
  const stage = r.u8()
  if (stage > STAGE_MAX) throw new Refused('BadCode', `stage ${stage}`)
  const code = r.u8()
  checkAnswerFlags(flags, code)
  const version = flags & HAS_VERSION ? readPosition(r) : null
  const retryAfter = hasRetry(code) ? r.varintOrBig() : null
  const where = hasWhere(code) ? readText(r) : null
  const current = hasCurrent(code) ? readPosition(r) : null
  const reason = hasReason(code) ? readText(r) : null
  const result = flags & HAS_RESULT ? { value: readValue(r) } : null
  const methods = r.varintOrBig()
  const check = flags & HAS_CHECK ? readCheckAnswer(r) : null
  if (!r.done()) throw new Refused('Trailing')
  if (!(ask < SAFE_END && (retryAfter === null || retryAfter < SAFE_END) && methods < SAFE_END
    && (check === null || (check.incarnation < SAFE_END && check.groups.every((g) => g.incarnation < SAFE_END))))) {
    throw new Refused('UnsafeNumber', 'a number of 2^53 or more')
  }
  return { ask, stage, code, version, skipped: (flags & SKIPPED) !== 0, retryAfter, where, current, reason, result, methods, check }
}

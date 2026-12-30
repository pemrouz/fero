// ANSWER (SHAPES 7.5): a server's answer to one ask. The twin of wire's answer.rs.
//
// | # | Field | Bytes | When |
// |---|---|---|---|
// | 1 | ask number | varint | always |
// | 2 | stage | u8: 0 in slice 1; 1 and 2 NotZero, past 2 BadCode (11.6) | always |
// | 3 | code | u8: 0 done, else one of 11.7's refusal codes (BadCode for any other) | always |
// | 4 | version | a position | flag bit 3 |
// | 5 | skipped | flag bit 0, no byte | |
// | 6 | retry after | varint, milliseconds | code no-leader, moved, retry or 70 to 89 |
// | 7 | where | text | code moved |
// | 8 | current | a position | code conflict or fenced |
// | 9 | reason | text | code rule, invalid, schema or threw |
// | 10 | result | a value | flag bit 2 |
// | 11 | method table version | varint; 0 until slice 4 | always |
// | 12 | resource check answer | see below | flag bit 1 |
// | 13 | home incarnation | varint | code wrong-cluster |
// | 14 | grant | varint, 1 or more (BadCount for 0) | flag bit 4 |
// | 15 | places | a cursor's fields 4 to 6, 0 to 16 slots | flag bit 5 |
//
// The bytes say which fields follow, so a reader needs no memory of the ask. **One legal
// form**: bits 0, 2, 3 and 5 only with code 0; at most one of bits 0, 3 and 5; bits 2 and 3
// together only as bits 2 and 3 are, with code 0: an op's done answer, its version and the value
// it made; bit 1 never with wrong-cluster (124), since a failed check is answered with it clear. Flags that
// do not fit are refused BadFlags. The code is 0 or one of the 77 refusal codes 11.7 names (0 to
// 26, 50 to 60, 70 to 75, 90 to 93, 100 to 109, 120 to 132, 140 to 146), checked before the
// flags, so an unnamed code is BadCode: the client never reads a refusal it cannot name.
//
// **Field 12**, in order: the resource id (id16); the protocol version (u8); the home group's
// incarnation (varint); the method table, a varint count, 0 until slice 4 (NotZero); the layout,
// a varint count of runs, each a first slot (u16), a length (varint), a group number (u16) and
// the slot's version as four zero bytes (NotZero); the groups, a varint count, each a group
// number (u16), an incarnation (varint), a varint count of members, each a peer id (u64, a
// bigint), a member id (id16) and an address (text), then the leader hint, a member index (u8),
// 255 for none. The layout has one legal form, the whole map: its runs start at slot 0, each
// where the last ended, each of a slot or more, and end at exactly 4,096; two touching runs are
// never of one group; the groups' numbers strictly rise, and every run's group is listed; a
// group's members strictly rise by peer id. Anything else is BadLayout. A leader hint is below
// its group's count of members, or 255 (BadCode). As in wire, a run whose group is not listed
// is found only once every group is read, so a later group's own fault is named first.
//
// The ask number, the retry after, the method table version and the incarnations, field 13's
// too, are JavaScript numbers, refused UnsafeNumber from 2^53 once every other check has passed. A run's
// length is a JavaScript number too: one past 4,096 is BadLayout already. The writer refuses
// what the read refuses, puts a field only with the code or flag that carries it (a field given
// that the bytes cannot hold, or missing where they need one, is Unencodable), and leaves the
// writer as it was.
import { Reader, Writer, Refused, SAFE_END, checkList, checkUint, isWide } from './num.ts'
import { CONFLICT, DONE, FENCED, INVALID, MOVED, RULE, SCHEMA, THREW, WRONG_CLUSTER, isNamed } from './code.ts'
import { SLOTS } from './slot.ts'
import { readText, putText } from './text.ts'
import { readValue, putValue } from './value.ts'
import { type Parts, putPosition, readPosition } from './version.ts'
import { ANSWER, checkFlags, message } from './frame.ts'
import { PLACES_MOST, type SlotAt, checkId16, putSlots, readId16, readSlots } from './cursor.ts'
import { checkStage, readStage } from './ask.ts'

/** Flag bit 0: skipped (field 5). */
const SKIPPED = 1
/** Flag bit 1: the resource check's answer follows (field 12). */
const HAS_CHECK = 2
/** Flag bit 2: a result follows (field 10). */
const HAS_RESULT = 4
/** Flag bit 3: a version follows (field 4). */
const HAS_VERSION = 8
/** Flag bit 4: a grant follows (field 14). */
const HAS_GRANT = 16
/** Flag bit 5: the places follow (field 15). */
const HAS_PLACES = 32

/** A leader hint that names no member. */
export const NO_LEADER_HINT = 255

/** Whether a code carries field 6, retry after: no-leader, moved, retry and the "not now" codes, 70 to 89. */
export const hasRetry = (code: number): boolean => (code >= 140 && code <= 142) || (code >= 70 && code <= 89)
/** Whether a code carries field 7, where: moved. */
export const hasWhere = (code: number): boolean => code === MOVED
/** Whether a code carries field 8, current: conflict and fenced. */
export const hasCurrent = (code: number): boolean => code === CONFLICT || code === FENCED
/** Whether a code carries field 9, reason: rule, invalid, schema and threw. */
export const hasReason = (code: number): boolean => code === RULE || code === INVALID || code === SCHEMA || code === THREW
/** Whether a code carries field 13, home incarnation: wrong-cluster. */
export const hasHome = (code: number): boolean => code === WRONG_CLUSTER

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
  /** Field 13: the answering server's home incarnation for the checked name, 0 when it holds no copy. */
  home: number | null
  /**
   * Field 14: the most writes the client keeps unanswered to the group, its leader's word on an
   * answer to a write (spec/SURFACE.md 5.19 pick 7; V5-99). A reader names it only when it rides.
   */
  grant?: number | null
  /**
   * Field 15: on a call's done, each slot its run wrote and the last version it gave there; none
   * when it wrote more than it can name (spec/METHODS.md pick 20). Named only when it rides.
   */
  places?: readonly SlotAt[] | null
}

/** Checks the flags against the code and each other: BadFlags when they do not fit. */
const checkAnswerFlags = (flags: number, code: number): void => {
  const one = flags & (SKIPPED | HAS_VERSION | HAS_PLACES)
  if ((code !== DONE && flags & (one | HAS_RESULT))
    || one & (one - 1)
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
  return wide
}

/** Puts an ANSWER message in its one legal form. A refusal leaves the writer as it was. */
export const putAnswer = (w: Writer, a: Answer): void => {
  if (typeof a.skipped !== 'boolean') throw new Refused('Unencodable', `skipped of ${String(a.skipped)}`)
  const grant = a.grant ?? null
  const places = a.places ?? null
  const flags = (a.skipped ? SKIPPED : 0) | (a.check !== null ? HAS_CHECK : 0) | (a.result !== null ? HAS_RESULT : 0) | (a.version !== null ? HAS_VERSION : 0)
    | (grant !== null ? HAS_GRANT : 0) | (places !== null ? HAS_PLACES : 0)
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
    if (carried(hasReason(code), a.reason, 'reason')) putText(w, a.reason as string)
    if (a.result !== null) putValue(w, a.result.value)
    wide = isWide(a.methods, 'method table version') || wide
    w.varint(wide ? 0 : a.methods)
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
    if (wide) throw new Refused('UnsafeNumber', 'a number of 2^53 or more')
  })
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
  let before = -1
  for (let i = 0; i < runs; i++) {
    const first = r.u16()
    const len = r.varintOrBig()
    const group = r.u16()
    if (r.u32() !== 0) throw new Refused('NotZero', 'a slot version')
    // A length past 2^53 reads as Infinity, so it is past the slots left; nothing is summed
    // before the length is checked against them.
    if (first !== next || len === 0 || len > SLOTS - next) throw new Refused('BadLayout', 'a run that is not where the last ended')
    if (group === before) throw new Refused('BadLayout', 'two touching runs of one group')
    before = group
    next += len
    layout.push({ first, len, group })
  }
  if (next !== SLOTS) throw new Refused('BadLayout', 'a layout that does not end at slot 4,096')
  const count = r.varintOrBig()
  const groups: Group[] = []
  const listed = new Set<number>()
  let last = -1
  for (let i = 0; i < count; i++) {
    const number = r.u16()
    const incarnation = r.varintOrBig()
    const n = r.varintOrBig()
    const members: Member[] = []
    let peerBefore = -1n
    for (let k = 0; k < n; k++) {
      const peer = r.u64()
      const id = readId16(r)
      members.push({ peer, id, address: readText(r) })
      if (peer <= peerBefore) throw new Refused('BadLayout', 'members that do not rise by peer id')
      peerBefore = peer
    }
    const leader = r.u8()
    if (leader !== NO_LEADER_HINT && leader >= n) throw new Refused('BadCode', 'a leader hint past the members')
    if (number <= last) throw new Refused('BadLayout', 'groups that do not rise')
    last = number
    listed.add(number)
    groups.push({ number, incarnation, members, leader })
  }
  if (layout.some((run) => !listed.has(run.group))) throw new Refused('BadLayout', 'a run whose group is not listed')
  return { resource, version, incarnation, layout, groups }
}

/** An ANSWER's body and flags, read strictly, in its one legal form. */
export const readAnswer = (flags: number, body: Uint8Array): Answer => {
  checkFlags(ANSWER, flags)
  const r = new Reader(body)
  const ask = r.varintOrBig()
  const stage = readStage(r)
  const code = r.u8()
  if (!isNamed(code)) throw new Refused('BadCode', `code ${code}`)
  checkAnswerFlags(flags, code)
  const version = flags & HAS_VERSION ? readPosition(r) : null
  const retryAfter = hasRetry(code) ? r.varintOrBig() : null
  const where = hasWhere(code) ? readText(r) : null
  const current = hasCurrent(code) ? readPosition(r) : null
  const reason = hasReason(code) ? readText(r) : null
  const result = flags & HAS_RESULT ? { value: readValue(r) } : null
  const methods = r.varintOrBig()
  const check = flags & HAS_CHECK ? readCheckAnswer(r) : null
  const home = hasHome(code) ? r.varintOrBig() : null
  const grant = flags & HAS_GRANT ? r.varintOrBig() : null
  // A grant always admits one write (field 14).
  if (grant === 0) throw new Refused('BadCount', 'a grant of 0')
  const places = flags & HAS_PLACES ? readSlots(r, true, PLACES_MOST) : null
  if (!r.done()) throw new Refused('Trailing')
  if (!(ask < SAFE_END && (retryAfter === null || retryAfter < SAFE_END) && methods < SAFE_END && (home === null || home < SAFE_END)
    && (grant === null || grant < SAFE_END)
    && (check === null || (check.incarnation < SAFE_END && check.groups.every((g) => g.incarnation < SAFE_END))))) {
    throw new Refused('UnsafeNumber', 'a number of 2^53 or more')
  }
  const a: Answer = { ask, stage, code, version, skipped: (flags & SKIPPED) !== 0, retryAfter, where, current, reason, result, methods, check, home }
  if (grant !== null) a.grant = grant
  if (places !== null) a.places = places
  return a
}

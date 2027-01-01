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
// | 9 | reason | text, one byte or more (BadFlags for none) | flag bit 6 |
// | 10 | result | a value | flag bit 2, with code 0 |
// | 12 | resource check answer | see below | flag bit 1 |
// | 13 | home incarnation | varint | code wrong-cluster |
// | 14 | grant | varint, 1 or more (BadCount for 0) | flag bit 4 |
// | 15 | places | a cursor's fields 4 to 6, 0 to 16 slots | flag bit 5 |
// | 16 | item | varint | flag bit 2, with a refusal's code |
//
// The bytes say which fields follow, so a reader needs no memory of the ask; none
// has number 11. **One legal
// form**: bits 0, 3 and 5 only with code 0, bit 6 only with another; at most one of bits 0, 3 and 5; bits 2 and 3
// together only as bits 2 and 3 are, with code 0: an op's done answer, its version and the value
// it made; bit 1 never with wrong-cluster (124), since a failed check is answered with it clear. Flags that
// do not fit are refused BadFlags. The code is 0 or one of the 77 refusal codes 11.7 names (0 to
// 26, 50 to 60, 70 to 75, 90 to 93, 100 to 109, 120 to 132, 140 to 146), checked before the
// flags, so an unnamed code is BadCode: the client never reads a refusal it cannot name.
//
// **Field 12**, in order: the resource id (id16); the protocol version (u8); the home group's
// incarnation (varint); the layout,
// a varint count of runs, each a first slot (u16), a length (varint), a group number (u16) and
// the slot's version as four zero bytes (NotZero); the groups, a varint count, each a group
// number (u16), an incarnation (varint), a varint count of members, each a peer id (u64, a
// bigint), a member id (id16) and an address (text), then the leader hint, a member index (u8),
// 255 for none. The layout has one legal form, the whole map: its runs start at slot 0, each
// where the last ended, each of a slot or more, and end at exactly 4,096; two touching runs are
// never of one group; the groups' numbers strictly rise, and every run's group is listed; a
// group's members strictly rise by peer id, then by address, since the servers of one folder are
// one member (spec/DISK.md 2.14). Anything else is BadLayout. A leader hint is below
// its group's count of members, or 255 (BadCode). As in wire, a run whose group is not listed
// is found only once every group is read, so a later group's own fault is named first.
//
// The ask number, the retry after and the incarnations, field 13's too, are JavaScript numbers, refused UnsafeNumber from 2^53 once every other check has passed. A run's
// length is a JavaScript number too: one past 4,096 is BadLayout already. A client only reads
// one: the writer is the server's half of the tests' (client/test/server-half.ts).
import { Reader, Refused, SAFE_END } from './num.ts'
import { CONFLICT, DONE, FENCED, MOVED, WRONG_CLUSTER, isNamed } from './code.ts'
import { SLOTS } from './slot.ts'
import { readText } from './text.ts'
import { readValue } from './value.ts'
import { type Parts, readPosition } from './version.ts'
import { ANSWER, checkFlags } from './frame.ts'
import { PLACES_MOST, type SlotAt, readId16, readSlots } from './cursor.ts'
import { readStage } from './ask.ts'

/** Flag bit 0: skipped (field 5). */
export const SKIPPED = 1
/** Flag bit 1: the resource check's answer follows (field 12). */
export const HAS_CHECK = 2
/** Flag bit 2: with done a result follows (field 10), with a refusal the place of the write refused (field 16). */
export const HAS_RESULT = 4
/** Flag bit 3: a version follows (field 4). */
export const HAS_VERSION = 8
/** Flag bit 4: a grant follows (field 14). */
export const HAS_GRANT = 16
/** Flag bit 5: the places follow (field 15). */
export const HAS_PLACES = 32
/** Flag bit 6: a refusal's reason follows (field 9), of one byte or more. */
export const HAS_REASON = 64

/** A leader hint that names no member. */
export const NO_LEADER_HINT = 255

/** Whether a code carries field 6, retry after: no-leader, moved, retry and the "not now" codes, 70 to 89. */
export const hasRetry = (code: number): boolean => (code >= 140 && code <= 142) || (code >= 70 && code <= 89)
/** Whether a code carries field 7, where: moved. */
export const hasWhere = (code: number): boolean => code === MOVED
/** Whether a code carries field 8, current: conflict and fenced. */
export const hasCurrent = (code: number): boolean => code === CONFLICT || code === FENCED
/** Whether a code carries field 13, home incarnation: wrong-cluster. */
export const hasHome = (code: number): boolean => code === WRONG_CLUSTER

/** One run of a layout (field 12, part 4): `len` slots from `first`, held by group `group`. */
export interface LayoutRun { first: number, len: number, group: number }

/** One member of a group (field 12, part 5). The peer id is 8 bytes, a bigint. */
export interface Member { peer: bigint, id: Uint8Array, address: string }

/** One group (field 12, part 5). `leader` is an index into `members`, 255 for none. */
export interface Group { number: number, incarnation: number, members: Member[], leader: number }

/** A resource check's answer (field 12). */
export interface CheckAnswer { resource: Uint8Array, version: number, incarnation: number, layout: LayoutRun[], groups: Group[], shape: Shape }

/** What rows a resource holds (field 12, part 6; `resource-shape.1`): each its own partition, none, or in groups. */
export const ROWS = 0, STREAM = 1, GROUPED = 2
export type Shape = typeof ROWS | typeof STREAM | typeof GROUPED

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
  /**
   * Field 16: on a batch's refusal for one of its writes, that write's place, from 0
   * (spec/SURFACE.md 5.8 pick 12). Named only when it rides.
   */
  item?: number
}

/** Checks the flags against the code and each other: BadFlags when they do not fit. */
export const checkAnswerFlags = (flags: number, code: number): void => {
  const one = flags & (SKIPPED | HAS_VERSION | HAS_PLACES)
  if (flags & (code === DONE ? HAS_REASON : one)
    || one & (one - 1)
    || (code === WRONG_CLUSTER && flags & HAS_CHECK)) {
    throw new Refused('BadFlags')
  }
}

/** A resource check's answer (field 12), read strictly; its incarnations are checked by the caller. */
const readCheckAnswer = (r: Reader): CheckAnswer => {
  const resource = readId16(r)
  const version = r.u8()
  const incarnation = r.varintOrBig()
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
    let addressBefore = ''
    for (let k = 0; k < n; k++) {
      const peer = r.u64()
      const id = readId16(r)
      const address = readText(r)
      members.push({ peer, id, address })
      if (peer < peerBefore || (peer === peerBefore && address <= addressBefore)) throw new Refused('BadLayout', 'members that do not rise by peer id and address')
      peerBefore = peer
      addressBefore = address
    }
    const leader = r.u8()
    if (leader !== NO_LEADER_HINT && leader >= n) throw new Refused('BadCode', 'a leader hint past the members')
    if (number <= last) throw new Refused('BadLayout', 'groups that do not rise')
    last = number
    listed.add(number)
    groups.push({ number, incarnation, members, leader })
  }
  if (layout.some((run) => !listed.has(run.group))) throw new Refused('BadLayout', 'a run whose group is not listed')
  const shape = r.u8()
  if (shape > GROUPED) throw new Refused('BadCode', 'a shape past the last')
  return { resource, version, incarnation, layout, groups, shape: shape as Shape }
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
  const reason = flags & HAS_REASON ? readText(r) : null
  if (reason === '') throw new Refused('BadFlags', 'a reason of no byte')
  const more = (flags & HAS_RESULT) !== 0
  const result = more && code === DONE ? { value: readValue(r) } : null
  const check = flags & HAS_CHECK ? readCheckAnswer(r) : null
  const home = hasHome(code) ? r.varintOrBig() : null
  const grant = flags & HAS_GRANT ? r.varintOrBig() : null
  // A grant always admits one write (field 14).
  if (grant === 0) throw new Refused('BadCount', 'a grant of 0')
  const places = flags & HAS_PLACES ? readSlots(r, true, PLACES_MOST) : null
  const item = more && code !== DONE ? r.varintOrBig() : null
  if (!r.done()) throw new Refused('Trailing')
  if (!(ask < SAFE_END && (retryAfter === null || retryAfter < SAFE_END) && (home === null || home < SAFE_END)
    && (grant === null || grant < SAFE_END) && (item === null || item < SAFE_END)
    && (check === null || (check.incarnation < SAFE_END && check.groups.every((g) => g.incarnation < SAFE_END))))) {
    throw new Refused('UnsafeNumber', 'a number of 2^53 or more')
  }
  const a: Answer = { ask, stage, code, version, skipped: (flags & SKIPPED) !== 0, retryAfter, where, current, reason, result, check, home }
  if (grant !== null) a.grant = grant
  if (places !== null) a.places = places
  if (item !== null) a.item = item
  return a
}

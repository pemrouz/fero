// An answer's message as a server writes it, the twin of wire's writer byte for byte, by the shared
// golden files: a call run again is given the answers its run had (play.ts), and the client's tests
// answer as a server does through it (client/test/server-half.ts, which says how a write refuses).
//
// A field goes only with the code or flag that carries it: one given that the bytes cannot hold, or
// missing where they need one, is Unencodable.
import {
  type Answer, type CheckAnswer, HAS_CHECK, HAS_GRANT, HAS_PLACES, HAS_REASON, HAS_RESULT, HAS_VERSION, NO_LEADER_HINT, SKIPPED,
  checkAnswerFlags, hasCurrent, hasHome, hasRetry, hasWhere,
} from '../client/src/codec/answer.ts'
import { checkStage } from '../client/src/codec/ask.ts'
import { DONE, isNamed } from '../client/src/codec/code.ts'
import { PLACES_MOST, checkId16, putSlots } from '../client/src/codec/cursor.ts'
import { ANSWER, message } from '../client/src/codec/frame.ts'
import { Refused, type Writer, checkList, checkUint, isWide } from '../client/src/codec/num.ts'
import { SLOTS } from '../client/src/codec/slot.ts'
import { putText } from '../client/src/codec/text.ts'
import { putValue } from '../client/src/codec/value.ts'
import { type Parts, putPosition } from '../client/src/codec/version.ts'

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
    let addressBefore = ''
    for (const m of g.members) {
      if (!(typeof m.peer === 'bigint' && m.peer >= 0n && m.peer < 1n << 64n)) throw new Refused('Unencodable', `a peer id of ${String(m.peer)}`)
      w.u64(m.peer)
      w.raw(checkId16(m.id, 'member id'))
      putText(w, m.address)
      if (m.peer < peerBefore || (m.peer === peerBefore && m.address <= addressBefore)) throw new Refused('BadLayout', 'members that do not rise by peer id and address')
      peerBefore = m.peer
      addressBefore = m.address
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

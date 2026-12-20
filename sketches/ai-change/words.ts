// A SKETCH, throwaway (README.md beside it): one recorded call's two sides, the record's and the
// new code's, read into plain words for diff.ts and real/run.ts.
import { type CallDiff, type NewEnd, handParts } from './compare.ts'
import { Reader } from '../../client/src/codec/num.ts'
import { readValue } from '../../client/src/codec/value.ts'
import { readAskWrite, type Ask } from '../../client/src/codec/ask.ts'
import { codeName } from '../../client/src/error.ts'

/** What the caller was told, at the call's end. */
export type End = { kind: 'returned', value: unknown } | { kind: 'refused', code: string, reason: unknown } | { kind: 'none' }
/** A write as plain words: `p4 = 37`, `p4 removed`. */
type Words = string

export const show = (v: unknown): string => {
  if (v === undefined) return 'undefined'
  try { return JSON.stringify(v) } catch { return String(v) }
}

export const endOf = (hands: readonly Uint8Array[]): End => {
  for (let k = hands.length - 1; k >= 0; k--) {
    const r = new Reader(handParts(hands[k] as Uint8Array).end)
    const outcome = r.u8()
    if (outcome === 1) return { kind: 'returned', value: readValue(r) }
    if (outcome === 2) {
      const code = r.u8()
      return { kind: 'refused', code: codeName(code) ?? `code ${code}`, reason: readValue(r) }
    }
  }
  return { kind: 'none' }
}
/** The end a call's hand-ins came to, as a caller is fed it; null while it has none. */
export const newEndOf = (hands: readonly Uint8Array[]): NewEnd | null => {
  for (let k = hands.length - 1; k >= 0; k--) {
    const r = new Reader(handParts(hands[k] as Uint8Array).end)
    const outcome = r.u8()
    if (outcome === 1) return { returned: true, value: readValue(r) }
    if (outcome === 2) {
      const code = r.u8()
      const reason = readValue(r)
      return { returned: false, code, reason: reason === undefined || reason === null ? null : String(reason) }
    }
  }
  return null
}

export const endText = (e: End): string => e.kind === 'returned' ? `returned ${show(e.value)}` : e.kind === 'refused' ? `refused ${e.code} (${show(e.reason)})` : 'no answer yet'

export const changeText = (c: { type: string, rows: readonly unknown[], path: readonly unknown[], value: unknown }): Words => {
  const where = [...c.rows, ...c.path].join('.')
  return c.type === 'remove' ? `${where} removed` : `${where} = ${show(c.value)}`
}

/** The call's own writes, handed in (rows of its group). */
export const writesOf = (hands: readonly Uint8Array[]): Words[] => hands.flatMap((h) => handParts(h).writes.map((w) => changeText(readAskWrite(new Reader(w.bytes)).change)))

/** The call's own asks (writes to the other group, nested calls), by call id: copies of one ask are one. */
export const asksOf = (asks: readonly Ask[]): Words[] => {
  const seen = new Set<number>()
  const out: Words[] = []
  for (const a of asks) {
    if (seen.has(a.callId)) continue
    seen.add(a.callId)
    if (a.call !== null) out.push(`call ${a.call.method}(${show(a.call.arg)}) on ${[...a.rows, ...a.path].join('.') || 'the root'}`)
    else if (a.item?.kind === 'write') out.push(changeText({ ...a.item.write.change, rows: [...a.item.write.change.rows] }))
  }
  return out
}

/** One call read into words, both sides. */
export interface Read {
  readonly d: CallDiff
  readonly where: string
  readonly was: { end: string, writes: Words[], asks: Words[] }
  readonly now: { end: string, writes: Words[], asks: Words[] }
  /** What moved, in a few words: the key a call is grouped by. */
  readonly moved: string
  /** The stand-ins the new side rests on. */
  readonly madeUp: readonly string[]
}

/** `at` names the run the call is from: `seed 3 ` in the world, empty in a real run. */
export const readCall = (at: string, d: CallDiff): Read => {
  const was = { end: endText(endOf(d.was)), writes: writesOf(d.was), asks: asksOf(d.wasAsks) }
  const now = { end: endText(endOf(d.now)), writes: writesOf(d.now), asks: asksOf(d.nowAsks) }
  const moved: string[] = []
  if (was.end !== now.end) moved.push(was.end.split(' ')[0] === now.end.split(' ')[0] ? 'its answer\'s value' : `its answer (${was.end.split(' ')[0]} to ${now.end.split(' ')[0]})`)
  if (was.writes.join() !== now.writes.join()) moved.push(was.writes.length === now.writes.length ? 'a write\'s value' : `its writes (${was.writes.length} to ${now.writes.length})`)
  if (was.asks.join() !== now.asks.join()) moved.push(was.asks.length === now.asks.length ? 'an own ask' : `its own asks (${was.asks.length} to ${now.asks.length})`)
  if (d.unfed.length > 0 && d.madeUp.length === 0) moved.push('waits on an answer no record holds')
  if (moved.length === 0 && d.differs !== null) moved.push(`its bytes only (${d.differs.replace(/^.*: /, '')})`)
  // A made-up answer that moved nothing is no difference; one that moved something is named.
  if (d.madeUp.length > 0 && moved.length > 0) moved.push('rests on a stand-in')
  return { madeUp: d.madeUp, d, where: `${at}server ${d.server} life ${d.life} link ${d.link} call ${d.ask}`, was, now, moved: moved.join(', ') }
}


// The lapse's monitors (server/DESIGN.md 2.12), at each seed's end with the TypeScript clients,
// over each group's committed log as server 0 holds it, `#sessions`' too, and the seed's history:
//
// - `after-lapse`: in each group, no record of a session after that group's end of it (a refusal
//   with code 60, `lapsed`), and no second end; no write told `lapsed` in its group's committed
//   log; and each group's end of a session comes after that session's lease remove in `#sessions`:
//   the remove is in `#sessions`' log, in a batch whose writer time is at or before the end's. The
//   world's servers read one clock, and a batch's writer time never falls in its log, so a group's
//   end sealed once the remove had committed and been fed carries a time at or past the remove's.
//   A write told `lapsed` has its session's end in its group's log.
// - `lapse-writer`: each lease row removed at most once and never written after its remove, and
//   on `lapse`, client 0's session that its stop let lapse removed by the seed's end.
//
// What it counts goes on the error stream: `lapse <config>: removed <n>, ended <n>, told lapsed
// <n>`.
//
// And M-lease (client DESIGN 5.1), over `#sessions`' logs and the lease writes each world client's
// watch saw: a session lapses only once its client could not have kept it. For each lease row removed whose session a world client wrote, but the session
// `lapse` stopped, with W the writer time of the row's last write before the remove and T the
// remove's (world ticks): a lease write of the session was made after W and at or before both
// W + `session.ms` and T (renewed in time, the world slow to send or commit it), or the answer
// the client took of the write W's record holds (the first to its then latest copy that ends a
// write) was not `done`, or none, or `done` at or after W + `session.ms` less the span (the
// client learned too late, or never, that its lease stood). And a session the
// client lost has a new one's register at the tick of the first word of it: a renew it took
// `conflict`, or a write or a call told `lapsed`. Its counts go on the error
// stream: `lease <config>: lapsed <n>, stopped <n>, renewed late <n>, answered late <n>, renews
// told conflict <n>`, the last the client's reach (f).
import { CONFLICT, DONE } from '../client/src/codec/code.ts'
import { type GroupLog, type Rec } from './log.ts'
import { type History } from './history.ts'
import { type LeaseTrip, type Watch, leaseTripKey } from './watch.ts'
import { START_MS } from './wasm.ts'

/** SHAPES 11.7's `lapsed`. */
export const LAPSED = 60

/** What one seed counted: lease rows removed, ends in the groups, writes told `lapsed`. */
export interface LapseCounts { removed: number, ended: number, told: number }

/** A red of these monitors. */
export class LapseRed extends Error {}

/** A lease row's session: 16 lower-case hex digits, not 0 and with bit 63 clear; else null. */
const sessionOf = (row: string | null): bigint | null => {
  if (row === null || !/^[0-9a-f]{16}$/.test(row)) return null
  const id = BigInt(`0x${row}`)
  return id !== 0n && id < 1n << 63n ? id : null
}

const hex = (s: bigint): string => s.toString(16).padStart(16, '0')

/** A session's lease as `#sessions` has it: the writer times of its register and of its remove, null while it stands. */
export interface Lease { readonly from: number, readonly gone: number | null }
/** Each session's lease, held to `lapse-writer`: removed once at most, and never written after. */
export const leasesOf = (sessions: readonly GroupLog[]): Map<bigint, Lease> => {
  const leases = new Map<bigint, Lease>()
  for (const r of sessions.flatMap((l) => l.records)) {
    const s = r.kind === 'change' ? sessionOf(r.row) : null
    if (s === null) continue
    const was = leases.get(s)
    if (was !== undefined && was.gone !== null) throw new LapseRed(`monitor: lapse-writer: the lease of session ${hex(s)} ${r.value === undefined ? 'removed twice' : 'written after its remove'} in #sessions`)
    leases.set(s, { from: was?.from ?? r.time, gone: r.value === undefined ? r.time : null })
  }
  return leases
}

/**
 * Checks one seed. `sessions` is `#sessions`' two logs, `logs` every other resource's; `stopped`
 * is the session `lapse` stopped client 0 in, or null.
 */
export const checkLapse = (sessions: readonly GroupLog[], logs: readonly GroupLog[], history: History, stopped: bigint | null): LapseCounts => {
  const removed = new Map([...leasesOf(sessions)].flatMap(([s, { gone }]) => (gone === null ? [] : [[s, gone] as const])))
  if (stopped !== null && !removed.has(stopped)) throw new LapseRed(`monitor: lapse-writer: client 0's session ${hex(stopped)}, stopped past its lease, was never removed`)
  // `after-lapse`, in each group.
  let ended = 0
  const endsOf = new Map<string, Map<bigint, Rec>>()
  for (const log of logs) {
    const ends = new Map<bigint, Rec>()
    endsOf.set(`${log.resource}/${log.group}`, ends)
    for (const r of log.records) {
      if (r.stream === null || r.kind === 'mark') continue
      const s = r.stream
      const end = ends.get(s)
      if (end !== undefined) {
        throw new LapseRed(`monitor: after-lapse: ${log.resource} group ${log.group} record ${r.at}: session ${hex(s)} has a ${r.kind === 'outcome' && r.refusal === LAPSED ? 'second end' : 'record'} after its end at record ${end.at}`)
      }
      if (r.kind !== 'outcome' || r.refusal !== LAPSED) continue
      const at = removed.get(s)
      if (at === undefined) throw new LapseRed(`monitor: after-lapse: ${log.resource} group ${log.group} record ${r.at} ends session ${hex(s)}, whose lease #sessions never removed`)
      if (r.time < at) throw new LapseRed(`monitor: after-lapse: ${log.resource} group ${log.group} record ${r.at} ends session ${hex(s)} at writer time ${r.time}, before its lease's remove at ${at}`)
      ends.set(s, r)
      ended++
    }
  }
  // No write told `lapsed` landed.
  let told = 0
  for (const w of history.writes) {
    if (w.answer === null || w.answer.done || w.answer.code !== 'lapsed') continue
    told++
    if (w.stream === null || w.number === null) throw new LapseRed(`monitor: after-lapse: client ${w.process}'s write to ${w.resource}/${w.row} told lapsed was never sent`)
    const group = w.slot >= 2048 ? 1 : 0
    const log = logs.find((l) => l.resource === w.resource && l.group === group)
    if (log === undefined) throw new LapseRed(`monitor: after-lapse: no log of ${w.resource} group ${group}`)
    const landed = log.records.find((r) => r.kind === 'change' && r.slot === w.slot && r.stream === w.stream && BigInt(r.number as number | bigint) === w.number)
    if (landed !== undefined) throw new LapseRed(`monitor: after-lapse: client ${w.process}'s write to ${w.resource}/${w.row} was told lapsed and is record ${landed.at} of group ${group}'s log`)
    if (endsOf.get(`${w.resource}/${group}`)?.has(w.stream) !== true) throw new LapseRed(`monitor: after-lapse: client ${w.process}'s write to ${w.resource}/${w.row} was told lapsed, and group ${group}'s log holds no end of session ${hex(w.stream)}`)
  }
  return { removed: removed.size, ended, told }
}

/** An ask told `lapsed`: its session, and the tick it was told at. */
export interface LapseTold { readonly stream: bigint, readonly at: number, readonly what: string }

/** What M-lease counted on one seed, and the client's reach (f). */
export interface LeaseCounts { lapsed: number, stopped: number, renewed: number, answered: number, conflicts: number }

/**
 * M-lease on one seed. `sessions` is `#sessions`' two logs, `watches` each world client's, `stopped`
 * the session `lapse` stopped client 0 in, or null; `sessionMs` the clients' `session.ms`; `others`
 * the asks told `lapsed` that the history does not hold, the judged writes and the rooms' calls.
 */
export const checkLease = (sessions: readonly GroupLog[], watches: readonly Watch[], history: History, stopped: bigint | null, sessionMs: number, others: readonly LapseTold[] = []): LeaseCounts => {
  const trips = new Map<string, LeaseTrip>()
  const made = new Map<bigint, number[]>()
  const c: LeaseCounts = { lapsed: 0, stopped: 0, renewed: 0, answered: 0, conflicts: 0 }
  // The first word each session was told of its lapse.
  const words = new Map<bigint, { at: number, what: string }>()
  const word = (stream: bigint | null, at: number | null, what: string): void => {
    if (stream !== null && at !== null && at < (words.get(stream)?.at ?? Infinity)) words.set(stream, { at, what })
  }
  for (const w of history.writes) if (w.answer?.done === false && w.answer.code === 'lapsed') word(w.stream, w.answered, `write to ${w.resource}/${w.row} was told lapsed`)
  for (const x of history.calls) if (x.answer?.ok === false && x.answer.code === 'lapsed') word(x.stream, x.answered, `call of ${x.method} was told lapsed`)
  for (const x of others) word(x.stream, x.at, `${x.what} was told lapsed`)
  for (const w of watches) {
    for (const [k, t] of w.leases) {
      trips.set(k, t)
      if (t.taken?.code !== CONFLICT) continue
      c.conflicts++
      word(t.stream, t.taken.at, `renew ${leaseTripKey(t.stream, t.number)} was told conflict`)
      // A new session's register at once (2.19 pick 5), a lease write of another stream made at that tick.
      const { at, what } = words.get(t.stream) as { at: number, what: string }
      if (![...w.leasesMade.values()].some((m) => m.stream !== t.stream && m.at === at)) {
        throw new LapseRed(`monitor: M-lease: client ${w.process}'s ${what} at ${at}, and no new session's register was made then`)
      }
    }
    for (const m of w.leasesMade.values()) {
      const at = made.get(m.stream) ?? []
      at.push(m.at)
      made.set(m.stream, at)
    }
  }
  const span = Math.floor(sessionMs / 3)
  for (const log of sessions) {
    const last = new Map<bigint, Rec>()
    for (const r of log.records) {
      if (r.kind !== 'change') continue
      const s = sessionOf(r.row)
      if (s === null) continue
      if (r.value !== undefined) {
        last.set(s, r)
        continue
      }
      const ats = made.get(s)
      if (ats === undefined) continue
      c.lapsed++
      if (s === stopped) {
        c.stopped++
        continue
      }
      const w = last.get(s)
      if (w === undefined || w.number === null) throw new LapseRed(`monitor: M-lease: session ${hex(s)}'s lease removed with no write of it before in #sessions group ${log.group}`)
      const W = w.time - START_MS
      const T = r.time - START_MS
      // A renew in time: made after W and by the lease's end, and by the remove.
      if (ats.some((at) => at > W && at <= W + sessionMs && at <= T)) {
        c.renewed++
        continue
      }
      const t = trips.get(leaseTripKey(s, w.number))
      // W's record is in the log, so a copy of its write went: the watch saw it.
      if (t === undefined) throw new LapseRed(`monitor: M-lease: session ${hex(s)}'s lease write ${String(w.number)}, its last before its remove, was never seen sent`)
      if (t.taken === null || t.taken.code !== DONE || t.taken.at >= W + sessionMs - span) {
        c.answered++
        continue
      }
      throw new LapseRed(`monitor: M-lease: session ${hex(s)} lapsed at ${T} with no lease write made after its last at ${W} and by ${W + sessionMs}, which it took done at ${t.taken.at}`)
    }
  }
  return c
}

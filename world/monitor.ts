// The client's monitors in the full-stack world (client DESIGN 5.1, a row each), run at a seed's
// end over its history, its watches and each group's committed log. M-ryw and M-inside run inline,
// in the app, through `rywFault` and `insideFault` here. Each red is
// `monitor: <name>: [client <e>: ]<text>`, with the tick of the line it read where it has one.
import { SLOTS, slotOfStep } from '../client/src/codec/slot.ts'
import { type Parts, readVersionText } from '../client/src/codec/version.ts'
import { LOG_READ, ONE_READ, PARTITION, WHOLE } from '../client/src/codec/flow.ts'
import { type LogRecord } from '../client/src/codec/record.ts'
import { putRecord } from '../client/test/server-half.ts'
import { Writer, sameBytes } from '../client/src/codec/num.ts'
import { BACKPRESSURE, MOVED, RETRY, codeName, codeNumber } from '../client/src/codec/code.ts'
import { type Place } from '../client/src/codec/cursor.ts'
import { type Fold, type GroupLog, type PlaceLike, type Rec, type Version, partOf, past } from './log.ts'
import { type CallbackOp, type CallOp, type DoneOp, type History, type WriteOp } from './history.ts'
import { STOCK } from './wasm.ts'
import { type CallTrips, type Picture, type Subscription, type Watch, type WriteTrip, callKey, cl3Of, isStill } from './watch.ts'

/** A red: its monitor, the tick it names where it has one, and its text. */
export class MonitorRed extends Error {
  readonly monitor: string
  readonly tick: number | null
  constructor(monitor: string, process: number | null, tick: number | null, text: string) {
    super(`monitor: ${monitor}: ${process === null ? '' : `client ${process}: `}${text}`)
    this.monitor = monitor
    this.tick = tick
  }
}

/** A link's last state after the heal: its rows and its place, as app code reads them. */
export interface Final {
  readonly process: number
  readonly resource: string
  /** The partition's row, or null for a whole link. */
  readonly part: string | null
  readonly rows: ReadonlyMap<string, unknown>
  readonly place: Place
}

/** What the monitors read of one seed. */
export interface SeedView {
  /** Each resource's plain fold over its two groups' logs. */
  readonly folds: ReadonlyMap<string, Fold>
  readonly history: History
  readonly watches: readonly Watch[]
  /** A resource's name by its id, or null for an id the world does not open. */
  readonly nameOf: (id: Uint8Array) => string | null
  /** The links that are not ready after the heal, each in words with its client. */
  readonly notReady: readonly { process: number, what: string }[]
  /** Each link's last state after the heal. */
  readonly finals: readonly Final[]
}

/** A value as the monitors compare it: the world's rows are numbers, so `Object.is` but for objects. */
export const same = (a: unknown, b: unknown): boolean =>
  Object.is(a, b) || (typeof a === 'object' && a !== null && typeof b === 'object' && b !== null && JSON.stringify(a) === JSON.stringify(b))

const seqText = (v: Version | undefined): string => (v === undefined ? 'no version' : `sequence ${v.seq}`)
export const show = (x: unknown): string => (x === undefined ? 'absent' : typeof x === 'number' && !Number.isFinite(x) ? String(x) : JSON.stringify(x))
const big = (n: number | bigint | null): bigint | null => (n === null ? null : BigInt(n))

/** The group of a slot: two groups split at slot 2,048 (the server page 2.4). */
export const groupOf = (slot: number): number => (slot >= SLOTS / 2 ? 1 : 0)

/** CL7's counts of a seed: calls with a copy on the frames, the still ones and their copies. */
export interface Trips { calls: number, still: number, copies: number }

/** Runs every monitor; throws a MonitorRed at the first red. Gives CL7's counts. */
export const checkSeed = (v: SeedView): Trips => {
  finish(v)
  f02(v)
  f02Calls(v)
  taken(v)
  order(v)
  for (const w of v.watches) move(w, v.nameOf)
  callbacks(v)
  doneAt(v)
  finals(v)
  realTime(v)
  mono(v)
  for (const w of v.watches) {
    const lag = flowOf(v, w)
    if (lag !== null) throw new MonitorRed('M-flow', w.process, null, `after the heal, ${lag}`)
  }
  return cl7(v)
}

/** M-finish: every write and read had one reaction, and every whole link is ready. */
const finish = (v: SeedView): void => {
  for (const w of v.history.writes) {
    if (w.answer === null || w.reactions !== 1) throw new MonitorRed('M-finish', w.process, w.invoked, `a write to ${w.resource} row ${w.row} had ${w.reactions} reactions after the heal`)
  }
  for (const r of v.history.reads) {
    if (r.answer === null || r.reactions !== 1) throw new MonitorRed('M-finish', r.process, r.invoked, `a read of ${r.resource} row ${r.row} had ${r.reactions} reactions after the heal`)
  }
  for (const c of v.history.calls) {
    if (c.answer === null || c.reactions !== 1) throw new MonitorRed('M-finish', c.process, c.invoked, `${callText(c)} had ${c.reactions} reactions after the heal`)
  }
  for (const n of v.notReady) throw new MonitorRed('M-finish', n.process, null, n.what)
}

/**
 * `taken` (client DESIGN 5.1; `client-sessions.1`): a write's answer is its latest copy's. For each
 * write the history holds an answer of with a stream, whose code some copy of the write was handed
 * (one the server gave, not one the client made: `closed`, or an end with no answer), one copy
 * that was then the write's latest was handed that code at the history's answer's tick. A write
 * told `done` may wait for its selection after its answer (`subscribe.25`), so for `done` the tick
 * is a bound, not an equal.
 */
const taken = (v: SeedView): void => {
  // Each watch's writes by resource name, row, stream and number.
  const trips = new Map<string, WriteTrip>()
  for (const x of v.watches) for (const t of x.writes.values()) trips.set(`${x.process}/${v.nameOf(t.resource)}/${t.row}/${t.stream}/${t.number}`, t)
  for (const w of v.history.writes) {
    if (w.answer === null || w.answered === null || w.stream === null || w.number === null) continue
    const t = trips.get(`${w.process}/${w.resource}/${w.row}/${w.stream}/${w.number}`)
    if (t === undefined) continue
    const code = w.answer.done ? 0 : codeNumber(w.answer.code)
    const handed = t.answers.filter((a) => a.code === code)
    if (handed.length === 0) continue
    const answered = w.answered
    if (handed.some((a) => a.latest && (code === 0 ? a.at <= answered : a.at === answered))) continue
    const first = handed[0] as WriteTrip['answers'][number]
    throw new MonitorRed('taken', w.process, w.answered, `a write to ${w.resource} row ${w.row} was told ${w.answer.done ? 'done' : w.answer.code} at ${w.answered}, an answer no copy then its latest had by then (first handed at ${first.at}, ${first.latest ? 'its latest' : 'an older copy'})`)
  }
}

/** A call in words: its method and argument, and its path. */
const callText = (c: CallOp): string => `a call ${c.method}(${c.arg}) on ${c.resource}${c.row === null ? '' : `.${c.row}`}`

const foldOf = (v: SeedView, resource: string): Fold => {
  const f = v.folds.get(resource)
  if (f === undefined) throw new MonitorRed('F-02', null, null, `no log of ${resource}`)
  return f
}

/** Whether `b` comes right after `a` in one entry, as the records of one merge, push or batch do, which share its one number (`judge`). */
const beside = (a: Rec, b: Rec): boolean => a.index === b.index && a.at + 1 === b.at

/**
 * F-02: an attempt applies at most once, and has no change after its refusal's record; a write
 * told `done` at v has its change record at v; one told `refused` has none.
 */
const f02 = (v: SeedView): void => {
  for (const [res, fold] of v.folds) {
    for (const log of fold.logs) {
      const changed = new Map<string, Rec>()
      const refused = new Map<string, Rec>()
      for (const r of log.records) {
        if (r.kind !== 'change' && r.kind !== 'outcome') continue
        const id = `${r.stream}/${r.slot}/${big(r.number)}`
        const what = `${res} group ${log.group} record ${r.at}`
        // A call's take record applies its attempt as a change does, and so does a remove of
        // nothing's record (`judged-writes.4`; `churn`).
        if (r.kind === 'change' || isTake(r) || isNothing(r)) {
          const was = changed.get(id)
          if (was !== undefined && !beside(was, r)) throw new MonitorRed('F-02', null, null, `${what} applies the attempt of record ${was.at} again (stream ${r.stream?.toString(16)}, slot ${r.slot}, number ${r.number})`)
          const no = refused.get(id)
          if (no !== undefined) throw new MonitorRed('F-02', null, null, `${what} applies an attempt whose refusal record ${no.at} came before it`)
          changed.set(id, r)
        } else if (r.refusal !== null) {
          const was = changed.get(id)
          if (was !== undefined) throw new MonitorRed('F-02', null, null, `${what} refuses the attempt record ${was.at} applied`)
          refused.set(id, r)
        }
      }
    }
  }
  for (const w of v.history.writes) {
    const a = w.answer
    if (a === null) continue
    const fold = foldOf(v, w.resource)
    if (a.done) {
      const r = a.version.epoch === 0 ? fold.at(w.slot, a.version.seq) : undefined
      // A field write's record holds its field's steps and value.
      const holds = r !== undefined && r.kind === 'change' && r.stream === w.stream && big(r.number) === w.number && r.row === w.row &&
        r.path.join('/') === (w.path ?? []).join('/') && same(r.value, w.value)
      if (!holds && !(w.value === undefined && removedNothing(fold, w, a.version))) {
        const field = (path: readonly string[] | undefined): string => (path === undefined || path.length === 0 ? '' : ` field ${path.join('.')}`)
        const there = r === undefined ? 'no record' : `a ${r.kind} of row ${r.row}${field(r.path)} to ${show(r.value)} (stream ${r.stream?.toString(16)}, number ${r.number})`
        throw new MonitorRed('F-02', w.process, w.answered, `a write to ${w.resource} row ${w.row}${field(w.path)} of ${show(w.value)} told done at ${a.text}, where the log holds ${there}`)
      }
    } else if (a.outcome === 'refused' && w.stream !== null) {
      // A remove of nothing's record applies its attempt too.
      const r = (fold.bySlot.get(w.slot) ?? []).find((x) => (x.kind === 'change' || isNothing(x)) && x.stream === w.stream && big(x.number) === w.number)
      if (r !== undefined) throw new MonitorRed('F-02', w.process, w.answered, `a write to ${w.resource} row ${w.row} told refused (${a.code}) has a change record at sequence ${r.seq}`)
    }
  }
}

/** Whether a record is a call's take record: an outcome with no change, the call taken (the kernel's DESIGN 2.5). */
export const isTake = (r: Rec): boolean => r.record.body.kind === 'outcome' && r.record.body.outcome.kind === 'call-taken'

/** A remove of nothing's record: an outcome with no change, logged so its writer's numbers hold (`judged-writes.4`). */
const isNothing = (r: Rec): boolean => r.record.body.kind === 'outcome' && r.record.body.outcome.kind === 'nothing'

/**
 * F-02 for a remove told `done` with no change at its version (`churn`): a remove of a row
 * not there is logged as a record with no change and answered with the row's version as it stood
 * (the kernel's judge, `judged-writes.4`). So its attempt has that record, the row's last change
 * before it is a remove or there is none, and the version told is that change's, or 0.
 */
const removedNothing = (fold: Fold, w: WriteOp, v: Parts): boolean => {
  const recs = fold.bySlot.get(w.slot) ?? []
  const at = recs.find((x) => isNothing(x) && x.stream === w.stream && big(x.number) === w.number && x.row === w.row)
  if (at === undefined) return false
  // The row's last change before the record: none, or a remove, since the row was not there.
  let last: Rec | undefined
  for (const x of recs) if (x.seq < at.seq && x.kind === 'change' && x.row === w.row) last = x
  if (last !== undefined && last.value !== undefined) return false
  return v.epoch === 0 && v.seq === (last?.seq ?? 0)
}

/**
 * F-02's call half, over each group's committed log: a call told `done` or `threw` has a copy on
 * its client's frames and exactly one take record in its slot under its stream and number; one with
 * no copy has none; any other at most one, which the walk above holds. A root call, which no group
 * judges, has none whatever its end: no take record under its stream with number 0; told `done` or
 * `threw`, it too has a copy on the frames.
 */
const f02Calls = (v: SeedView): void => {
  if (v.history.calls.length === 0) return
  const takes = new Map<string, Rec[]>()
  for (const [res, fold] of v.folds) {
    for (const log of fold.logs) {
      for (const r of log.records) {
        if (!isTake(r)) continue
        const id = `${res}/${r.stream}/${big(r.number)}`
        const list = takes.get(id)
        if (list === undefined) takes.set(id, [r])
        else list.push(r)
      }
    }
  }
  for (const c of v.history.calls) {
    const a = c.answer
    if (a === null) continue
    const all = c.stream === null ? [] : (takes.get(`${c.resource}/${c.stream}/${c.slot === null ? 0n : c.number}`) ?? [])
    const found = c.slot === null ? all : all.filter((r) => r.slot === c.slot)
    const end = a.ok ? 'told done' : `told ${a.code}`
    const ran = a.ok || a.code === 'threw'
    const where = (r: Rec | undefined): string => (r === undefined ? '' : `, at ${c.resource} group ${r.group} record ${r.at}`)
    const trips = c.stream === null || c.call === null ? undefined : v.watches.find((w) => w.process === c.process)?.calls.get(callKey(c.stream, c.call))
    const sent = (trips?.copies.length ?? 0) > 0
    // A call a server ran left the client first: one told so with no copy out was never sent.
    if (ran && !sent) throw new MonitorRed('F-02', c.process, c.answered, `${callText(c)} ${end} sent no copy on its client's frames`)
    if (c.slot === null) {
      if (found.length > 0) throw new MonitorRed('F-02', c.process, c.answered, `${callText(c)}, a root call ${end}, has a take record${where(found[0])}`)
      continue
    }
    if (!sent) {
      if (found.length > 0) throw new MonitorRed('F-02', c.process, c.answered, `${callText(c)} ${end} sent no copy, and has a take record${where(found[0])}`)
      continue
    }
    if (ran && found.length !== 1) {
      throw new MonitorRed('F-02', c.process, c.answered, `${callText(c)} ${end} has ${found.length} take records in slot ${c.slot} under its stream and number${where(found[1])}`)
    }
  }
}

/**
 * CL7: a still call sends one `ASK`. Each call on a client's frames is counted, and each still one
 * with its copies; a still call with more than one copy is red, and so is a still path call's copy
 * that went elsewhere than its routes named (`methods.1`).
 */
const cl7 = (v: SeedView): Trips => {
  const n: Trips = { calls: 0, still: 0, copies: 0 }
  for (const w of v.watches) {
    for (const t of w.calls.values()) {
      n.calls++
      if (!isStill(t)) continue
      n.still++
      n.copies += t.copies.length
      if (t.copies.length !== 1) throw new MonitorRed('CL7', w.process, (t.copies[1] as CallTrips['copies'][number]).at, `a still call (stream ${t.stream.toString(16)}, call ${t.call}, answered ${t.first?.code}) sent ${t.copies.length} copies`)
      // A path call's one copy goes where the client's routes named, its group's leader as the client knew it.
      const c = t.copies[0] as CallTrips['copies'][number]
      if (t.path && c.to !== null && c.target !== null && c.to !== c.target) throw new MonitorRed('CL7', w.process, c.at, `a still path call (stream ${t.stream.toString(16)}, call ${t.call}) went to ${c.to}, where its routes named ${c.target}`)
    }
  }
  return n
}

/**
 * M-move (client DESIGN 5.1; `subscribe.18`, `.20`), on one client's frames: a selection's `SUB`
 * after its subscription was sent away goes on with what it held. A selection is a resource's
 * group, selector, mode and key; one-time reads are left out, since their cursor is the floor.
 * (`.20`) After a subscription of it that had a picture or a run, or carried a cursor, ended by
 * `END retry`, `backpressure` or `moved`, or by its link's loss, the selection's next `SUB` carries
 * a cursor: its places stay; but for a picture behind what the client had been handed before it, if
 * its link was lost in the tick it came. (`.18`) After one ended by `END retry` or `backpressure` on
 * a server, or by its link's loss, its next `SUB` goes to another, unless every member of the group
 * may be among the servers the client left for it, a record the client clears once it holds them
 * all. The watch keeps a bound above that record: the server of each subscription of the selection
 * that ended, and of each link the client lost while the selection had no subscription out, which
 * its next one may have waited on. While the bound holds fewer than the group's members, the client
 * cannot have cleared its record, so a `SUB` back to the server it just left is red; once the bound
 * holds them all, the selection is not held to it again. A SUB after the app ended its last link on
 * the selection starts a new one, held to nothing before it; the end is placed among the SUBs by how
 * many the client had sent, not by its tick. A partition's SUB after the whole's picture covered it
 * is a new subscription from the whole's place (`selection.5`): it carries a cursor still, and its
 * record of servers left starts again.
 */
const move = (w: Watch, nameOf: SeedView['nameOf']): void => {
  const keyOf = (s: Subscription): string => `${[...s.resource].join('.')}/${s.group}/${s.selector}/${s.mode}/${s.key ?? ''}`
  const addressOf = (link: number): string | null => w.addresses.get(link) ?? null
  /** Each selection as it stands: its last SUB and where it is in the frames, the bound on the servers left, and whether the client may have cleared its record. */
  const seen = new Map<string, { last: Subscription, index: number, left: Set<string>, open: boolean }>()
  const ends = (s: Subscription, e: Watch['appEnds'][number]): boolean => nameOf(s.resource) === e.resource && (e.key === null ? s.selector === WHOLE : s.selector === PARTITION && s.key === e.key)
  // The app ended its last link on the selection between two SUBs, the `index`th and the `i`th of
  // the frames: the second starts a new one. Ordered by the SUBs sent, not by tick, since the app
  // ends a link and connects it again in one tick.
  const anew = (s: Subscription, i: number, index: number): boolean => w.appEnds.some((e) => e.subs > index && e.subs <= i && ends(s, e))
  // The whole's picture covered partition `s` after the `index`th SUB and before the `i`th, its own.
  const covered = (s: Subscription, i: number, index: number): boolean => s.selector === PARTITION && w.subs.some((x) =>
    x.selector === WHOLE && x.group === s.group && x.mode === s.mode && sameBytes(x.resource, s.resource) && x.pictures.some((p) => p.subs > index && p.subs <= i))
  /** The servers of the links lost from `from` to `to`, both in. */
  const lost = (into: Set<string>, from: number, to: number): void => {
    for (const d of w.downs) {
      const a = addressOf(d.link)
      if (a !== null && d.at >= from && d.at <= to) into.add(a)
    }
  }
  for (const [i, s] of w.subs.entries()) {
    // A log reader is `log-exact`'s (readers.ts), on `log` alone.
    if (s.selector === ONE_READ || s.selector === LOG_READ) continue
    const key = keyOf(s)
    let was = seen.get(key)
    if (was !== undefined && anew(s, i, was.index)) was = undefined
    if (was === undefined) {
      // A new selection: before its first SUB it may have waited on any link lost since the seed's start.
      const left = new Set<string>()
      const from = w.appEnds.filter((e) => e.subs <= i && ends(s, e)).at(-1)?.at ?? 0
      lost(left, from, s.at)
      seen.set(key, { last: s, index: i, left, open: left.size < w.members })
      continue
    }
    const { last, index } = was
    was.last = s
    was.index = i
    if (last.end === null || last.end.at > s.at) continue
    const sent = last.end.by === 'link' || (last.end.by === 'server' && (last.end.code === RETRY || last.end.code === BACKPRESSURE || last.end.code === MOVED))
    // What the client held a place by: a picture or a run on the subscription, or the cursor it carried.
    // A picture behind what the client has seen is not taken, nor the runs after it, and the `END` it
    // then owes dies with a link lost in that tick.
    const { end } = last
    const left = (p: Picture): boolean => p.behind && end.by === 'link' && p.at === end.at
    const taken = last.pictures.some((p) => !left(p))
    const held = taken ? 'had a picture' : last.runs.some((r) => !r.afterPicture) ? 'had a run' : last.cursor !== null ? 'carried a cursor' : null
    if (sent && held !== null && s.cursor === null) {
      throw new MonitorRed('M-move', w.process, s.at, `sub ${s.sub} on link ${s.link} went with no cursor after sub ${last.sub}, which ${held}, was sent away (${last.end.by} ${last.end.code})`)
    }
    if (covered(s, i, index)) {
      was.left = new Set()
      lost(was.left, 0, s.at)
      was.open = was.left.size < w.members
      continue
    }
    const from = addressOf(last.link)
    if (from !== null) was.left.add(from)
    lost(was.left, last.end.at, s.at)
    // The client clears its record when it holds every member: past this, it may have.
    if (was.left.size >= w.members) was.open = false
    const leave = last.end.by === 'link' || (last.end.by === 'server' && (last.end.code === RETRY || last.end.code === BACKPRESSURE))
    if (was.open && w.members > 1 && leave && from !== null && addressOf(s.link) === from) {
      const why = last.end.by === 'link' ? 'whose link it lost' : `which ended sub ${last.sub} with END ${last.end.code === RETRY ? 'retry' : 'backpressure'}`
      throw new MonitorRed('M-move', w.process, s.at, `sub ${s.sub} went back to ${from}, ${why}${last.end.by === 'link' ? ` under sub ${last.sub}` : ''}, while ${w.members - was.left.size} member(s) were not left`)
    }
  }
}

/**
 * M-order: each stream's change records in one slot have rising numbers, in log order; a record
 * of a slot leader's own stream, 0, has its slot sequence for its number, a room write's its
 * first record's (`stream-numbers.12`);
 * and the numbers a stream skips are its writer's holes, and asks behind a call keep their order.
 */
const order = (v: SeedView): void => {
  for (const [res, fold] of v.folds) {
    for (const log of fold.logs) {
      const last = new Map<string, bigint>()
      let before: Rec | null = null
      for (const r of log.records) {
        const one = before !== null && beside(before, r) && before.stream === r.stream && before.number === r.number
        before = r
        if (r.kind !== 'change' || r.stream === null) continue
        const what = `${res} group ${log.group} record ${r.at}`
        const id = `${r.stream}/${r.slot}`
        const n = big(r.number) as bigint
        if (r.stream === 0n && !one && n !== BigInt(r.seq)) throw new MonitorRed('M-order', null, null, `${what}: the slot leader's own stream in slot ${r.slot} has number ${n} at sequence ${r.seq}`)
        const was = last.get(id)
        if (was !== undefined && (n < was || (n === was && !one))) throw new MonitorRed('M-order', null, null, `${what}: stream ${r.stream.toString(16)} slot ${r.slot} commits number ${n} after ${was}`)
        last.set(id, n)
      }
    }
  }
  holes(v)
  behindCalls(v)
  aloneCalls(v)
}

/**
 * A number a stream skips in a slot is one its writer gave up: a write refused with no record
 * (`stream-numbers.2`), or a call (`.14`). So a write of the history with no record, below a number
 * of its stream that has one, was told an answer that leaves a hole.
 */
const holes = (v: SeedView): void => {
  const top = new Map<string, bigint>()
  const held = new Set<string>()
  for (const [res, fold] of v.folds) {
    for (const [slot, recs] of fold.bySlot) {
      for (const r of recs) {
        if (r.stream === null || r.stream === 0n) continue
        const id = `${res}/${r.stream}/${slot}`
        const n = big(r.number) as bigint
        if (r.kind !== 'mark') held.add(`${id}/${n}`)
        if (n > (top.get(id) ?? 0n)) top.set(id, n)
      }
    }
  }
  for (const w of v.history.writes) {
    if (w.stream === null || w.number === null || w.answer === null) continue
    const id = `${w.resource}/${w.stream}/${w.slot}`
    if (w.number > (top.get(id) ?? 0n) || held.has(`${id}/${w.number}`)) continue
    if (!leavesHole(w.answer)) {
      throw new MonitorRed('M-order', w.process, w.answered, `a write to ${w.resource} row ${w.row} told ${w.answer.done ? 'done' : w.answer.code} has no record under its number ${w.number}, which stream ${w.stream.toString(16)} skips in slot ${w.slot}`)
    }
  }
}

/**
 * Whether an answer leaves its write's number a hole, by the client's list (client/DESIGN.md 2.4,
 * "Holes"): a refusal with no record, outcome `refused`; and, outcome `unknown` where an earlier
 * copy may have been taken, a not-now code (70 to 89) or `wrong-cluster` on any copy, which the
 * leader gives before it reads the stream's table, `methods-only`, which the server that receives the
 * write gives, and `closed`.
 */
const leavesHole = (a: NonNullable<WriteOp['answer']>): boolean => {
  if (a.done) return false
  const n = codeNumber(a.code)
  return a.outcome === 'refused' || (n >= 70 && n < 90) || ['wrong-cluster', 'methods-only', 'closed'].includes(a.code)
}

/** The values a call's handler writes that its argument names: none where the method makes one, or throws. */
const valuesOf = (c: CallOp): number[] => (c.method === 'twice' ? [c.arg, c.arg + 1] : ['add', 'boom', 'bump'].includes(c.method) ? [] : [c.arg])

/** How many of the seed's calls, on any row, and writes to `row` give `value`. */
const usesOf = (h: History): (resource: string, row: string, value: unknown) => number => {
  const uses = new Map<string, number>()
  const use = (id: string): void => { uses.set(id, (uses.get(id) ?? 0) + 1) }
  for (const c of h.calls) for (const x of valuesOf(c)) use(`${c.resource}//${x}`)
  for (const w of h.writes) use(`${w.resource}/${w.row}/${String(w.value)}`)
  return (resource, row, value) => (uses.get(`${resource}//${String(value)}`) ?? 0) + (uses.get(`${resource}/${row}/${String(value)}`) ?? 0)
}

/**
 * A call on a row acts alone there (`method-steps.1`, `.2`, `.3`), by the row's versions in the log:
 * an `add` told `done`, a `race`'s too, wrote its value right after the one it read; a `twice` told `done` wrote its
 * two one right after the other; and a `boom`, which throws, left nothing. The last two only where no
 * other call or write gives the value. Gives how many calls it held.
 */
export const aloneCalls = (v: Pick<SeedView, 'folds' | 'history'>): number => {
  const uses = usesOf(v.history)
  let held = 0
  for (const c of v.history.calls) {
    // What `race` gives is its `add`'s, on the row that one names.
    const added = (c.method === 'add' || c.method === 'race') && c.answer?.ok === true ? c.answer.value as { at: string, was: unknown, now: unknown } : null
    const row = added === null ? c.row : added.at.slice(c.resource.length + 1)
    if (row === null || c.answer === null) continue
    const versions = v.folds.get(c.resource)?.rows.get(row) ?? []
    const red = (what: string): never => { throw new MonitorRed('alone', c.process, c.answered, `${callText(c)} ${what}`) }
    if (added !== null) {
      const { was, now } = added
      if (!versions.some((x, k) => x.value === now && same(versions[k - 1]?.value ?? 0, was))) red(`read ${show(was)} and wrote ${show(now)}, which no version of its row is right after`)
    } else if (c.method === 'boom' && uses(c.resource, row, c.arg) === 0) {
      const left = versions.find((x) => x.value === c.arg)
      if (left !== undefined) red(`threw, and its row holds what it wrote at sequence ${left.seq}`)
    } else if (c.method === 'twice' && c.answer.ok && [c.arg, c.arg + 1].every((x) => uses(c.resource, row, x) === 1)) {
      const k = versions.findIndex((x) => x.value === c.arg)
      if (k < 0 || versions[k + 1]?.value !== c.arg + 1) red(`did not write ${c.arg} and ${c.arg + 1} one right after the other`)
    } else continue
    held++
  }
  return held
}

/**
 * `O1Def` of models/call-stream, over the log (`stream-numbers.16`): once a call on a row was told
 * `done` or `threw`, each change its run made there comes before each change of its writer's later
 * asks to that row. The world's handlers write their call's value, there or on another row, so a
 * value that one ask alone has tells whose a change is; an ask that shares its value, or whose
 * method makes one, `add` or `bump`, or keeps none, `boom`, is passed over. Gives how many pairs it
 * held.
 */
export const behindCalls = (v: Pick<SeedView, 'folds' | 'history'>): number => {
  interface Asked { readonly number: bigint, readonly row: string, readonly values: readonly unknown[], readonly call: CallOp | null }
  const uses = usesOf(v.history)
  // Each writer's asks to a row.
  const writers = new Map<string, { resource: string, row: string, asks: Asked[] }>()
  const ask = (resource: string, row: string | null, stream: bigint | null, number: bigint | null, values: readonly unknown[], call: CallOp | null): void => {
    if (row === null || stream === null || number === null) return
    const id = `${resource}/${row}/${stream}`
    const a = { number, row, values, call }
    const w = writers.get(id)
    if (w === undefined) writers.set(id, { resource, row, asks: [a] })
    else w.asks.push(a)
  }
  for (const c of v.history.calls) ask(c.resource, c.row, c.stream, c.number, valuesOf(c), c)
  if (writers.size === 0) return 0
  for (const w of v.history.writes) ask(w.resource, w.row, w.stream, w.number, [w.value], null)
  let pairs = 0
  for (const { resource, row, asks } of writers.values()) {
    const versions = v.folds.get(resource)?.rows.get(row) ?? []
    const alone = (x: unknown): boolean => uses(resource, row, x) === 1
    asks.sort((a, b) => (a.number < b.number ? -1 : 1))
    const changes = asks.map((a) => (a.values.every(alone) ? versions.filter((x) => a.values.includes(x.value)) : []))
    asks.forEach(({ call }, i) => {
      const last = changes[i]?.at(-1)
      if (call === null || call.answer === null || last === undefined || !(call.answer.ok || call.answer.code === 'threw')) return
      for (let k = i + 1; k < asks.length; k++) {
        const next = changes[k]?.[0]
        if (next === undefined) continue
        pairs++
        if (next.seq < last.seq) throw new MonitorRed('M-order', call.process, call.answered, `${callText(call)} told ${call.answer.ok ? 'done' : call.answer.code} changed its row at sequence ${last.seq}, after its writer's later ask ${asks[k]?.number} did at ${next.seq}`)
      }
    })
  }
  return pairs
}

/**
 * A number of a row, for `total`: an absent row is 0, and so is a NaN, which `base`'s scripted
 * frames write to `orders` row `p0`: no running total can carry a NaN once it is overwritten.
 */
const num = (x: unknown, process: number, at: number, what: string): number => {
  if (x === undefined || Number.isNaN(x)) return 0
  // On `churn` a row is an object, `{ n }`: its number is its field's.
  if (typeof x === 'object' && x !== null && !Array.isArray(x) && Object.keys(x).length === 1 && 'n' in x) return num((x as { n: unknown }).n, process, at, `${what}'s field n`)
  if (typeof x !== 'number' || !Number.isFinite(x)) throw new MonitorRed('total', process, at, `${what} is ${show(x)}, not a number`)
  return x
}

/** Whether a row counts for `total`: one an app writes numbers to, not one of `judge`'s, which hold any value (judge.ts). */
const sums = (row: string): boolean => !row.startsWith('j')

/** The rows a link holds at a place by the plain fold: every row, or the partition's alone. */
const wantAt = (fold: Fold, place: PlaceLike, part: string | null): Map<string, Version> => {
  const all = fold.rowsAt(place)
  if (part === null) return all
  const w = all.get(part)
  return w === undefined ? new Map() : new Map([[part, w]])
}

/** A link's name in a red. */
const linkOf = (resource: string, part: string | null): string => (part === null ? resource : `${resource} (the link on row ${part})`)

/** M-rows: a link's rows are the plain fold's at its place. */
const rowsAre = (rows: ReadonlyMap<string, unknown>, want: ReadonlyMap<string, Version>, p: number, at: number | null, what: string): void => {
  for (const [row, value] of rows) {
    const w = want.get(row)
    if (w === undefined) throw new MonitorRed('M-rows', p, at, `${what} holds row ${row} at ${show(value)}, which the fold at its place does not hold`)
    if (!same(value, w.value)) throw new MonitorRed('M-rows', p, at, `${what} row ${row} is ${show(value)}, the fold's ${show(w.value)} at ${seqText(w)}`)
  }
  for (const [row, w] of want) {
    if (!rows.has(row)) throw new MonitorRed('M-rows', p, at, `${what} lacks row ${row}, which the fold holds at ${seqText(w)}`)
  }
}

/** M-cover: a callback's place is its row's one slot, or, on a whole link, an entry of each group's log, read whole. */
const covers = (c: CallbackOp, fold: Fold, what: string): void => {
  const at = c.place
  if (c.part !== null) {
    if (!('slot' in at) || at.slot !== slotOfStep(c.part)) throw new MonitorRed('M-cover', c.process, c.at, `a callback of ${what} has a place of ${'slot' in at ? `slot ${at.slot}` : `${at.length} groups`}, not its row's slot`)
  } else if ('slot' in at || at.length !== fold.logs.length || at.some((x) => x.count !== 0)) {
    throw new MonitorRed('M-cover', c.process, c.at, `a callback's place is ${show(at)}, not an entry read whole in each of ${fold.logs.length} groups`)
  }
}

/** F-04: a callback's place is nowhere below the one before, `prev`. */
const wentBack = (c: CallbackOp, prev: Place): void => {
  const at = c.place
  if ('slot' in at || 'slot' in prev) {
    if ('slot' in at && 'slot' in prev && past(prev.at, at.at)) throw new MonitorRed('F-04', c.process, c.at, `slot ${at.slot}'s place went back from sequence ${prev.at.seq} to ${at.at.seq}`)
    return
  }
  for (const x of at) {
    const was = prev.find((y) => y.group === x.group)
    if (was !== undefined && x.index < was.index) throw new MonitorRed('F-04', c.process, c.at, `group ${x.group}'s place went back from entry ${was.index} to ${x.index}`)
  }
}

/**
 * F-04, M-rows, `total`, M-cover and M-time at each callback of each link: client 0's whole
 * link, and on `base` client 1's partition link.
 */
const callbacks = (v: SeedView): void => {
  const links = new Map<string, CallbackOp[]>()
  for (const c of v.history.callbacks) {
    const id = `${c.process}/${c.resource}/${c.part ?? ''}`
    const list = links.get(id)
    if (list === undefined) links.set(id, [c])
    else list.push(c)
  }
  for (const list of links.values()) {
    let prev: CallbackOp | null = null
    let total = 0
    for (const c of list) {
      // A link's first call: a link made again (on `churn`) starts afresh.
      if (c.first) {
        prev = null
        total = 0
      }
      const p = c.process
      const fold = foldOf(v, c.resource)
      const what = linkOf(c.resource, c.part)
      covers(c, fold, what)
      if (prev !== null) wentBack(c, prev.place)
      const place = fold.placed(c.place)
      const had = prev === null ? null : fold.placed(prev.place)
      const want = wantAt(fold, place, c.part)
      rowsAre(c.rows, want, p, c.at, what)
      // Each row's value at the callback before: absent at the first.
      const before = (row: string): unknown => (had === null ? undefined : fold.rowAt(row, had.get(slotOfStep(row)))?.value)
      const was = (row: string): number | undefined => (had === null ? undefined : fold.rowAt(row, had.get(slotOfStep(row)))?.seq)
      // The rows whose version moved since the callback before; all, at the first.
      const moved = new Set<string>()
      for (const row of fold.rows.keys()) {
        if (c.part !== null && row !== c.part) continue
        const now = fold.rowAt(row, place.get(slotOfStep(row)))
        if (now?.seq !== was(row)) moved.add(row)
      }
      for (const e of c.diff) {
        const w = want.get(e.key)
        if (prev !== null && !moved.has(e.key)) throw new MonitorRed('F-04', p, c.at, `an entry for ${what} row ${e.key}, whose version did not move`)
        const b = before(e.key)
        if (!same(e.prev, b)) throw new MonitorRed('F-04', p, c.at, `an entry for ${what} row ${e.key} whose prev is ${show(e.prev)}, the fold's ${show(b)} at the callback before`)
        const type = b === undefined ? 'add' : w === undefined ? 'remove' : 'update'
        if (e.type !== type) throw new MonitorRed('F-04', p, c.at, `an entry of type ${e.type} for ${what} row ${e.key}, which went from ${show(b)} to ${show(w?.value)}`)
        if (e.type === 'remove') continue
        if (w === undefined) throw new MonitorRed('F-04', p, c.at, `an entry for ${what} row ${e.key}, which the fold at the place does not hold`)
        const ver = e.version === undefined ? null : readVersionText(e.version)
        if (ver === null || ver.epoch !== 0 || ver.seq !== w.seq) throw new MonitorRed('F-04', p, c.at, `an entry for ${what} row ${e.key} at version ${e.version}, the fold's at ${seqText(w)}`)
        if (!same(e.row, w.value)) throw new MonitorRed('F-04', p, c.at, `an entry for ${what} row ${e.key} of ${show(e.row)}, the fold's ${show(w.value)}`)
      }
      for (const row of moved) {
        const now = want.get(row)?.value
        if (!same(before(row), now) && !c.diff.some((e) => e.key === row)) throw new MonitorRed('F-04', p, c.at, `${what} row ${row} went from ${show(before(row))} to ${show(now)} with no entry`)
      }
      // `total`: the rows' sum, the total kept from the entries, the fold's sum.
      let rows = 0
      for (const [row, value] of c.rows) if (sums(row)) rows += num(value, p, c.at, `row ${row}`)
      for (const e of c.diff) if (sums(e.key)) total += num(e.row, p, c.at, `an entry's row ${e.key}`) - num(e.prev, p, c.at, `an entry's prev of ${e.key}`)
      let folded = 0
      for (const [row, w] of want) if (sums(row)) folded += num(w.value, p, c.at, `the fold's row ${row}`)
      if (rows !== total || total !== folded) throw new MonitorRed('total', p, c.at, `${what}: the rows sum to ${rows}, the entries kept ${total}, the fold sums to ${folded}`)
      // M-time: a commit's entries are one run's, of one batch, and its time is that batch's
      // writer time. A run with no row changed (a refusal's record alone) makes no commit, so the
      // place may move past other batches' records too.
      if (c.time !== undefined && c.diff.length > 0) {
        const batches = new Map<string, Rec>()
        for (const e of c.diff) {
          if (e.version === undefined) continue
          const ver = readVersionText(e.version)
          const r = fold.at(slotOfStep(e.key), ver.seq)
          if (r !== undefined) batches.set(`${r.group}/${r.batch}`, r)
        }
        if (batches.size > 1) {
          const which = [...batches.values()].map((r) => `group ${r.group} batch ${r.batch} (time ${r.time})`).join(', ')
          throw new MonitorRed('M-time', p, c.at, `one commit of ${what}, time ${c.time}, has entries of ${batches.size} batches: ${which}`)
        }
        for (const r of batches.values()) {
          if (r.time !== c.time) throw new MonitorRed('M-time', p, c.at, `a commit of ${what} has time ${c.time}, its batch's writer time is ${r.time}`)
        }
      }
      prev = c
    }
  }
}

/**
 * M-rows on each link's last state, after the heal: its place has reached each slot's last
 * record in the log (each slot of its own for a partition), and its rows are the fold's there.
 * A run a client took and never folded, or folded and never called back, is red here.
 */
const finals = (v: SeedView): void => {
  for (const f of v.finals) {
    const fold = foldOf(v, f.resource)
    const behind = behindOf(fold, f)
    if (behind !== null) throw new MonitorRed('M-rows', f.process, null, behind)
    rowsAre(f.rows, wantAt(fold, fold.placed(f.place), f.part), f.process, null, `${linkOf(f.resource, f.part)}, after the heal,`)
  }
}

/**
 * Where a link's place is behind the log's last record of a slot it covers (each slot for a
 * whole link, its row's for a partition), in words, or null. The heal waits until no link is,
 * since a link between subscriptions (its `SUB` held back after a lost link) can be ready and
 * behind when every write is answered.
 */
export const behindOf = (fold: Fold, f: Final): string | null => {
  const place = fold.placed(f.place)
  for (const [slot, list] of fold.bySlot) {
    if (f.part !== null && slot !== slotOfStep(f.part)) continue
    const last = list[list.length - 1] as Rec
    const at = place.get(slot)
    if (at === undefined || at.seq < last.seq) {
      return `${linkOf(f.resource, f.part)} ends at ${at === undefined ? 'no place' : `sequence ${at.seq}`} in slot ${slot}, where the log's last record is at ${last.seq}`
    }
  }
  return null
}

/** TEST-13's fast check: of two writes to a row told `done`, one answered before the other was invoked has the lower version, or, both removes, the same. */
const realTime = (v: SeedView): void => {
  const rows = new Map<string, typeof v.history.writes>()
  for (const w of v.history.writes) {
    if (w.answer === null || !w.answer.done) continue
    const id = `${w.resource}/${w.row}`
    const list = rows.get(id)
    if (list === undefined) rows.set(id, [w])
    else list.push(w)
  }
  for (const list of rows.values()) {
    for (const a of list) {
      for (const b of list) {
        if (a === b || a.answered === null || !(a.answered < b.invoked)) continue
        const va = (a.answer as { version: Parts, text: string }), vb = (b.answer as { version: Parts, text: string })
        // A remove of nothing is told the version the row stood at (`judged-writes.4`), so a remove
        // after a remove may be told the same one (`churn`).
        const nothing = a.value === undefined && b.value === undefined && vb.version.epoch === va.version.epoch && vb.version.seq === va.version.seq
        if (!past(vb.version, va.version) && !nothing) {
          throw new MonitorRed('TEST-13', b.process, b.answered, `a write to ${b.resource} row ${b.row} invoked at tick ${b.invoked} is done at ${vb.text}, not past ${va.text}, told at tick ${a.answered} to client ${a.process}`)
        }
      }
    }
  }
}

/**
 * M-mono: a read's value is the row's at some version at or past the highest the process had seen of it.
 * `fresh-read` (spec/READS.md, "The world"): a fresh one's at or past the highest any client had been told
 * `done` at before it was made, and its version names the row it gave.
 */
const mono = (v: SeedView): void => {
  for (const r of v.history.reads) {
    if (r.answer === null || !r.answer.ok) continue
    const fold = foldOf(v, r.resource)
    const { value, version } = r.answer
    const floor = r.floor
    const by = r.fresh === true ? 'fresh-read' : 'M-mono'
    const all = fold.rows.get(r.row) ?? []
    const vs = all.filter((x) => floor === null || x.seq >= floor.seq)
    // The row as it stood at the floor counts too: a remove of nothing tells the version the row
    // stood at, 0 before its first change, where it is absent (`judged-writes.4`; `churn`).
    const at = floor === null ? undefined : all.filter((x) => x.seq <= floor.seq).at(-1)
    const fits = (floor === null ? value === undefined : same(at?.value, value)) || vs.some((x) => same(x.value, value))
    if (!fits) {
      throw new MonitorRed(by, r.process, r.answered, `a read of ${r.resource} row ${r.row} gave ${show(value)}, which no version at or past ${floor === null ? 'the start' : `sequence ${floor.seq}`} holds`)
    }
    if (version === undefined) continue
    const at1 = readVersionText(version).seq
    if ((floor !== null && at1 < floor.seq) || !same(all.find((x) => x.seq === at1)?.value, value)) {
      throw new MonitorRed(by, r.process, r.answered, `a read of ${r.resource} row ${r.row} gave ${show(value)} at version ${version}, ${floor !== null && at1 < floor.seq ? `below sequence ${floor.seq}, told done before it` : 'where the log holds another value'}`)
    }
  }
}

/** A record's slot as a reader finds it: its row's, or a bare mark's own. */
const slotOfRecord = (rec: LogRecord): number | null => {
  const b = rec.body
  if (b.kind === 'change') return slotOfStep(b.change.rows[0] as string | number)
  if (b.kind === 'outcome') return slotOfStep(b.rows[0] as string | number)
  if (b.kind === 'mark') return b.slot
  return null
}

/** A record's bytes, as the log and a `DELTA` both carry them (`subscribe.32`). */
const bytesOf = (rec: LogRecord, w: Writer): Uint8Array => {
  w.clear()
  putRecord(w, rec)
  return w.copy()
}

/**
 * M-flow and M-time over one client's frames, as far as the records go. Gives the first
 * subscription still open that lacks records of its group's log after its start (its row's
 * alone on a partition's link), in words, or null: the heal waits until there is none, and
 * after it one is red.
 */
export const flowOf = (v: Pick<SeedView, 'folds' | 'nameOf'>, w: Watch): string | null => {
  let lag: string | null = null
  const p = w.process
  if (w.fault !== null) throw new MonitorRed('M-flow', p, null, w.fault)
  // CL3's count of SUBs, by its own name.
  const cl3 = cl3Of(w)
  if (cl3 !== null) throw new MonitorRed('CL3', p, null, cl3)
  const scratch = new Writer(256)
  for (const s of w.subs) {
    if (s.selector === LOG_READ) continue
    const where = `link ${s.link} sub ${s.sub}`
    if (s.fault !== null) throw new MonitorRed('M-flow', p, s.at, `${where}: ${s.fault}`)
    const name = v.nameOf(s.resource)
    if (name === null) throw new MonitorRed('M-flow', p, s.at, `${where}: a SUB of a resource the world does not open`)
    // Its log goes with it: drop.ts holds what its links show.
    if (name === STOCK) continue
    const fold = v.folds.get(name)
    if (fold === undefined) throw new MonitorRed('M-flow', p, s.at, `${where}: a SUB of ${name}, whose log the monitors do not read`)
    const log: GroupLog | undefined = fold.logs[s.group]
    if (log === undefined) throw new MonitorRed('M-flow', p, s.at, `${where}: a SUB of group ${s.group} of ${name}`)
    if (s.selector !== WHOLE && s.key === null) throw new MonitorRed('M-flow', p, s.at, `${where}: a selector ${s.selector} with no key`)
    const mine = (row: string | null): boolean => (s.selector === WHOLE ? true : row !== null && (row === s.key || partOf(row) === s.key))
    if (s.pictures.length > 1) throw new MonitorRed('M-flow', p, s.at, `${where}: ${s.pictures.length} pictures on one subscription`)
    const pic = s.pictures[0]
    for (const pi of s.pictures) picture(s, pi, fold, where, mine)
    const before = s.runs.filter((r) => !r.afterPicture)
    if (pic !== undefined && before.length > 0) throw new MonitorRed('M-flow', p, before[0]?.at ?? s.at, `${where}: a run before its picture`)
    const from = pic === undefined ? s.cursor : pic.place
    const start: PlaceLike = from === null ? { get: () => undefined } : fold.placed(from)
    const expected = log.records.filter((r) => mine(r.row) && r.seq > (start.get(r.slot)?.seq ?? 0))
    let next = 0
    let time = 0
    let firstRun = true
    for (const { run, at } of s.runs) {
      time = firstRun ? run.timeStep : time + run.timeStep
      firstRun = false
      // A resume starts at the batch holding a record past its cursor, so records at or below
      // the start may come in the runs up to and with the first new record, and never after.
      const joined = next > 0
      const batches = new Map<number, Rec>()
      for (const rec of run.records) {
        const slot = slotOfRecord(rec)
        const r = slot === null ? undefined : fold.at(slot, rec.seq)
        if (slot === null || r === undefined || r.group !== s.group) {
          throw new MonitorRed('M-flow', p, at, `${where}: a record of slot ${slot} sequence ${rec.seq} the group's log does not hold`)
        }
        if (!sameBytes(bytesOf(rec, scratch), bytesOf(r.record, scratch))) {
          throw new MonitorRed('M-flow', p, at, `${where}: slot ${slot} sequence ${rec.seq} is not the log's record there (group ${r.group} record ${r.at})`)
        }
        batches.set(r.batch, r)
        if (!mine(r.row)) throw new MonitorRed('M-flow', p, at, `${where}: a record of row ${r.row} on a link of row ${s.key}`)
        if (r.seq <= (start.get(slot)?.seq ?? 0)) {
          if (joined) throw new MonitorRed('M-flow', p, at, `${where}: slot ${slot} sequence ${r.seq}, from before its start, in a run after one past it`)
          continue
        }
        const want = expected[next]
        if (want !== r) {
          const what = want === undefined ? 'no record' : `slot ${want.slot} sequence ${want.seq}`
          throw new MonitorRed('M-flow', p, at, `${where}: slot ${slot} sequence ${r.seq}, where the log's next after its start is ${what}`)
        }
        next++
      }
      if (batches.size > 1) throw new MonitorRed('M-time', p, at, `${where}: one run holds records of ${batches.size} batches`)
      for (const r of batches.values()) {
        if (r.time !== time) throw new MonitorRed('M-time', p, at, `${where}: a run's time is ${time}, its batch's writer time ${r.time}`)
        if (s.selector === WHOLE && run.index !== r.index) throw new MonitorRed('M-flow', p, at, `${where}: a run of entry ${run.index}, its batch's entry ${r.index}`)
      }
    }
    if (s.end === null && next < expected.length && lag === null) {
      const want = expected[next] as Rec
      lag = `${where}, open, has ${next} of the ${expected.length} records of ${name} group ${s.group} after its start, the next slot ${want.slot} sequence ${want.seq}`
    }
  }
  return lag
}

/** A picture's rows are the plain fold's at its place: the group's rows, or those its key names. */
const picture = (s: Subscription, pic: NonNullable<Subscription['pictures'][number]>, fold: Fold, where: string, mine: (row: string | null) => boolean): void => {
  const p = s.process
  const want = new Map<string, Version>()
  if (pic.place === null) throw new MonitorRed('M-flow', p, pic.at, `${where}: a picture with no place`)
  const place = fold.placed(pic.place)
  if (s.selector === WHOLE) {
    // The slots beside the entry are the group's written to by it, each at its last sequence there.
    const said = pic.slots.map((x) => `${x.slot} at ${x.at.seq}`).join(', ')
    const wrote = [...fold.bySlot].filter(([, list]) => list[0]?.group === s.group).map(([slot]) => ({ slot, seq: place.get(slot)?.seq ?? 0 })).filter((x) => x.seq > 0).sort((a, b) => a.slot - b.slot)
    const held = wrote.map((x) => `${x.slot} at ${x.seq}`).join(', ')
    if (said !== held) throw new MonitorRed('M-flow', p, pic.at, `${where}: a picture names slots ${said}, the fold's at its entry are ${held}`)
  }
  for (const [row, w] of fold.rowsAt(place)) {
    if (groupOf(slotOfStep(partOf(row))) === s.group && mine(row)) want.set(row, w)
  }
  const got = new Set<string>()
  for (const row of pic.rows) {
    const key = row.key.join('/')
    got.add(key)
    const w = want.get(key)
    if (w === undefined) throw new MonitorRed('M-flow', p, pic.at, `${where}: a picture holds row ${key}, which the fold at its place does not`)
    if (row.version.epoch !== 0 || row.version.seq !== w.seq || !same(row.value, w.value)) {
      throw new MonitorRed('M-flow', p, pic.at, `${where}: a picture's row ${key} is ${show(row.value)} at sequence ${row.version.seq}, the fold's ${show(w.value)} at ${seqText(w)}`)
    }
  }
  for (const [row, w] of want) {
    if (!got.has(row)) throw new MonitorRed('M-flow', p, pic.at, `${where}: a picture lacks row ${row}, which the fold holds at ${seqText(w)}`)
  }
}

/** Whether a code is of block 140 (140 to 159), fero's own, by its name or as `code <n>`. */
const insideCode = (code: string): boolean => {
  const bare = /^code (\d+)$/.exec(code)
  if (bare !== null) return Number(bare[1]) >= 140 && Number(bare[1]) < 160
  for (let n = 140; n < 160; n++) if (codeName(n) === code) return true
  return false
}

/** What M-inside reads of a rejection: its type, code, outcome and hint. */
export interface Rejection { readonly isFeroError: boolean, readonly code: unknown, readonly outcome: unknown, readonly hint: unknown, readonly text: string }

/**
 * M-inside, at a reaction: a rejection app code reads is a FeroError whose code is not of block
 * 140, whose outcome is `refused` or `unknown`, and whose hint is a text that is not empty. Gives
 * the red's text, or null.
 */
export const insideFault = (process: number, e: Rejection, what: string): string | null => {
  if (!e.isFeroError) return `monitor: M-inside: client ${process}: ${what} failed with no FeroError: ${e.text}`
  if (typeof e.code !== 'string' || insideCode(e.code) || (e.outcome !== 'refused' && e.outcome !== 'unknown') || typeof e.hint !== 'string' || e.hint === '') {
    return `monitor: M-inside: client ${process}: ${what} failed with code ${String(e.code)}, outcome ${String(e.outcome)}, hint ${JSON.stringify(e.hint)}`
  }
  return null
}


/**
 * M-ryw, at a `done` reaction: where a selection holds the write's row, its place there is at or
 * past the write's version, and so is the cursor of the link app code holds over that row. `at`
 * is that place in the row's slot, `what` whose it is. Gives the red, or null. A whole link's
 * cursor says a slot's place only beside the log, so it is read at the seed's end (`doneAt`).
 */
export const rywFault = (w: Omit<DoneOp, 'place'>, what: string, at: Parts | undefined): MonitorRed | null =>
  at !== undefined && !past(w.version, at) ? null
    : new MonitorRed('M-ryw', w.process, w.at, `a write to ${w.resource} row ${w.row} told done at sequence ${w.version.seq}, where ${what} is at ${at === undefined ? 'no place' : `sequence ${at.seq}`}`)

/** M-ryw of each whole link's cursor. */
const doneAt = (v: SeedView): void => {
  for (const w of v.history.dones) {
    const red = rywFault(w, 'the whole link\'s cursor', foldOf(v, w.resource).placed(w.place).get(slotOfStep(w.row)))
    if (red !== null) throw red
  }
}

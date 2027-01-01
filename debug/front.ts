// The line calls of one server start: what the app's code asked of the kernel, and what it was told.
// Both are on its front thread's tape (SHAPES 10.4, kinds 24 and 30), in the order they were made,
// so a call is cut out of them with no replay (spec/RECORDER.md 2.1).
import { Reader } from '../client/src/codec/num.ts'
import { KIND } from '../server/calls.ts'
import { CALL } from '../server/items.ts'
import { type Cut, Knows, type LineCall, cut, itemsOf } from './cut.ts'
import { END, NOTES, entriesOf, readNotes, readRootEnd } from './entries.ts'
import { type Event, STOOD, eventsOf, stoodOf } from './events.ts'
import { questionsOf, readSaid } from './questions.ts'

const TICK = 3, DIGEST = 17, CALLED = 24, HELD = 27
/** What a line call gave. */
export const GAVE = 30

/** A line call's tape kind, by its number (SHAPES 10.1). */
export const OPENS = 8
const CALLS: Readonly<Record<number, number>> = { 1: KIND.handIn, 2: KIND.take, 3: KIND.sub, 4: KIND.health, 5: KIND.drainTape, 6: KIND.read, 7: KIND.listen, [OPENS]: KIND.open, 9: KIND.fresh, 10: KIND.step }

/**
 * A front's record of a line call (kind 24): the call's tape kind and its input, and the threads a
 * take gathered, each above the one before. Null for a record not of that form.
 */
export const recordOf = (record: Uint8Array): { call: { kind: number, body: Uint8Array }, threads: number[] } | null => {
  const kind = CALLS[record[0] ?? 0]
  if (kind === undefined) return null
  if (kind !== KIND.take) return { call: { kind, body: record.subarray(1) }, threads: [] }
  try {
    const r = new Reader(record, 1)
    r.varint()
    const end = r.at, threads = Array.from({ length: r.varint() }, () => r.varint())
    if (!r.done() || threads.some((t, k) => t <= (threads[k - 1] ?? -1))) return null
    return { call: { kind, body: record.subarray(1, end) }, threads }
  } catch { return null }
}

/** What a tape says of a call is what it gave (SHAPES 10.4, kind 30) for these alone. */
export const SAID: ReadonlySet<number> = new Set([KIND.take, KIND.read, KIND.open, KIND.step])

/**
 * The calls on a front's tape files, each file's next after the one before it, the first made
 * first. One at their end is not among them while what it gave may still come. With files from
 * later in the life, `before` is told what stood as the first of them began, and a call's `input`
 * is counted from there.
 */
export function* lineCalls(files: readonly string[], before = new Knows()): Generator<LineCall> {
  let last: LineCall | null = null, time = 0, input = 0, event = -1
  const calls = function* (events: Iterable<Event>): Generator<LineCall> { for (const { kind, body } of events) {
    if (kind === STOOD) {
      if (event >= 0) continue
      const { trips, events } = stoodOf(body)
      for (const c of calls(events)) before.pass(c)
      // The last call is still to come, with what it gave.
      Object.assign(before, { takes: 0, trips: trips - Number((last as LineCall | null)?.kind === KIND.take) });
      // A file's name says which of the life's events its first is.
      [input, event] = [0, Number(/\d+$/.exec(files[0] as string)?.[0]) - 1]
      // What stood has no place of its own: the call whose answer alone is here was made right before.
      if (last !== null) last = { ...(last as LineCall), input, event }
      continue
    }
    event++
    if (kind !== DIGEST && kind !== HELD && kind !== GAVE) input++
    if (kind === TICK) time = new Reader(body, 8).u64OrBig()
    if (kind === CALLED) {
      if (last !== null) yield last
      const { call } = recordOf(body) as { call: { kind: number, body: Uint8Array } }
      last = { ...call, gave: 0, bytes: null, time, input, event }
      if (SAID.has(call.kind)) continue
      yield last
      last = null
    }
    if (kind === GAVE && last !== null) {
      const r = new Reader(body, 1), gave = r.varint()
      yield { ...last, gave, bytes: last.kind !== KIND.open && r.u8() === 1 ? body.subarray(r.at) : null }
      last = null
    }
  } }
  for (const file of files) yield* calls(eventsOf(file))
}

/** A call by the link it came up with and its number there. */
export interface Name { readonly link: number, readonly ask: number }

/** The call on the root whose run made its own asks in `stream`; null where no note names it. */
export const runOf = (files: readonly string[], stream: bigint): Name | null => {
  for (const c of lineCalls(files)) if (c.kind === KIND.handIn) {
    for (const x of entriesOf(c.body)) if (x.verb === NOTES) {
      const n = readNotes(x.body).find((n) => n.kind === 'stream' && n.stream === stream)
      if (n !== undefined) return n
    }
  }
  return null
}

/** Whether the call `name` comes up with `c`. */
const comes = (c: LineCall, { link, ask }: Name): boolean => [...itemsOf(c, CALL)].some((it) => it.kind === CALL && it.link === link && it.ask.ask === ask)

/** The last of `files` in which the call `name` comes up, its place among them; -1 for none. */
export const fileOf = (files: readonly string[], name: Name): number => files.findLastIndex((f) => { for (const c of lineCalls([f])) if (comes(c, name)) return true; return false })

/** What a recording has of a call: the call, and the front's tape files it is in; or what it lacks for it, the files of when it came up, which have gone, or room for all the call was told. */
export type Found = { readonly call: Cut, readonly files: readonly string[] } | { readonly lacks: 'start' | 'room' }

/**
 * The call `name`, from the front's tape files, the first of them the one it came up in or an
 * earlier; null where it came up in none of them by the time `until`. One that is not there may
 * have come up in a take there was no room for.
 */
export const callOf = (files: readonly string[], name: Name, until = Infinity): Found | null => {
  const mine = (x: Name): boolean => x.link === name.link && x.ask === name.ask
  const before = new Knows(), line: LineCall[] = []
  let over = false, missed = false, lacks = false
  for (const c of lineCalls(files, before)) {
    if (line.length === 0 && !comes(c, name)) {
      if (c.time > until) break
      before.pass(c)
      if (c.kind === KIND.take && c.gave > 0 && c.bytes === null) missed = true
      continue
    }
    // What a step was given by itself comes down with the hand-in behind it.
    if (over && c.kind === KIND.take) break
    line.push(c)
    const asked = c.kind === KIND.step ? questionsOf(new Reader(c.body)) : []
    if (c.gave > 0 && c.bytes === null && (c.kind === KIND.take || c.kind === KIND.read || asked.some(mine))) lacks = true
    if (c.bytes !== null && asked.some(mine)) {
      const said = readSaid(c.bytes, asked)
      over = asked.some((q, i) => mine(q) && q.end !== null && (said[i]?.said === 'stands' || said[i]?.said === 'late'))
    }
    if (c.kind !== KIND.handIn) continue
    if (over || [...entriesOf(c.body)].some((x) => x.verb === END && mine(readRootEnd(x.body)))) break
  }
  const call = lacks ? undefined : cut(line, before).find(mine)
  if (call !== undefined) return { call, files }
  return lacks || missed ? { lacks: 'room' } : null
}

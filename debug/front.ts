// The line calls of one server start: what the app's code asked of the kernel, and what it was told.
// Both are on its front thread's tape (SHAPES 10.4, kinds 24 and 30), in the order they were made,
// so a call is cut out of them with no replay (spec/RECORDER.md 2.1).
import { Reader } from '../client/src/codec/num.ts'
import { KIND } from '../server/calls.ts'
import { CALL } from '../server/items.ts'
import { type Cut, Knows, type LineCall, cut, itemsOf } from './cut.ts'
import { END, NOTES, entriesOf, readNotes, readRootEnd } from './entries.ts'
import { eventsOf } from './events.ts'
import { questionsOf, readSaid } from './questions.ts'

const TICK = 3, DIGEST = 17, CALLED = 24, HELD = 27
/** What a line call gave. */
export const GAVE = 30

/** A line call's tape kind, by its number (SHAPES 10.1). */
const CALLS: Readonly<Record<number, number>> = { 1: KIND.handIn, 2: KIND.take, 3: KIND.sub, 4: KIND.health, 5: KIND.drainTape, 6: KIND.read, 7: KIND.listen, 8: KIND.open, 9: KIND.fresh, 10: KIND.step }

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
const SAID: ReadonlySet<number> = new Set([KIND.take, KIND.read, KIND.open, KIND.step])

/** The calls on a front's tape files, the first made first. One at their end is not among them while what it gave may still come. */
export function* lineCalls(files: readonly string[]): Generator<LineCall> {
  let last: LineCall | null = null, time = 0, input = 0, event = -1
  for (const file of files) for (const { kind, body } of eventsOf(file)) {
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
  }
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

/** What a recording has of a call: the call; or what it lacks for it, the life's start, whose files have gone, or room for all the call was told. */
export type Found = { readonly call: Cut } | { readonly lacks: 'start' | 'room' }

/**
 * The call `name` as a life has it, from the front's tape files, its first among them; null where
 * it never came up in it. One that is not there may have come up in a take there was no room for.
 */
export const callOf = (files: readonly string[], { link, ask }: Name): Found | null => {
  const mine = (x: Name): boolean => x.link === link && x.ask === ask
  const before = new Knows(), line: LineCall[] = []
  let over = false, lacks = false
  for (const c of lineCalls(files)) {
    if (line.length === 0 && ![...itemsOf(c, CALL)].some((it) => it.kind === CALL && mine({ link: it.link, ask: it.ask.ask }))) {
      before.pass(c)
      if (c.kind === KIND.take && c.gave > 0 && c.bytes === null) lacks = true
      continue
    }
    if (line.length === 0) lacks = false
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
  if (line.length === 0 && !lacks) return null
  return lacks ? { lacks: 'room' } : { call: cut(line, before).find(mine) as Cut }
}

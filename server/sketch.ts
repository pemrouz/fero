// A throwaway sketch (sketches/two-methods/FRAME.md), never shipped: what both forms of a method
// share. The dials a resource's methods run by, call 6's sketch reads, and values walked by path.
import type { Step } from '../client/src/codec/change.ts'
import { putSteps, readSteps } from '../client/src/codec/change.ts'
import { Reader, Writer } from '../client/src/codec/num.ts'
import { readValue } from '../client/src/codec/value.ts'
import { type Parts, readPosition } from '../client/src/codec/version.ts'
import { DEEP } from '../client/src/write.ts'
import { line } from './line.ts'

/** How a resource's methods called on a path run. */
export interface Dials {
  /** 'step' is form A; 'plain' is form B, the default. */
  readonly form: 'step' | 'plain'
  /** A: whether calls to one partition run one after the other. */
  readonly line: boolean
  /** A: what a read gives. */
  readonly reads: 'newest' | 'committed'
  /** A: whether what was read is checked at the log end; false is the "line only" control. */
  readonly check: boolean
  /** A: the try from which a step's partition is held for it; 0 never. */
  readonly hold: number
  /** A: whether a step reaches every row of its group, as in a resource kept in one log. */
  readonly wide: boolean
}

const PLAIN: Dials = { form: 'plain', line: false, reads: 'committed', check: false, hold: 0, wide: false }
const dials = new Map<string, Dials>()

/** Sets how `name`'s methods run, before its open. */
export const methodsRun = (name: string, d: Partial<Dials>): void => {
  dials.set(name, { ...PLAIN, line: true, reads: 'newest', check: true, hold: 4, ...d })
}
export const dialsOf = (name: string): Dials => dials.get(name) ?? PLAIN

/** Makes a row of `name` two steps deep: a partition's rows. Before its open, on servers and clients. */
export const deep = (name: string): void => { DEEP.add(name) }

/** An op, as the kernel's sketch reads it. */
export const op = {
  incr: (by: number, bounds: { min?: number, max?: number } = {}): unknown =>
    ({ $op: [by, bounds.min ?? null, bounds.max ?? null] }),
}

/** One row as a read gives it. */
export interface RowRead { readonly here: boolean, readonly version: Parts, readonly value: unknown }

let room = new Uint8Array(1 << 16)
/** How many line reads and step hand-ins were made. */
export const tally = { reads: 0, steps: 0, clashes: 0, gaveUp: 0, runs: 0, calls: 0, waited: 0, tries: 0, rounds: 0, holds: 0 }

/** What one read asks: a row at the log end, as of the last take fit for a check, or as of it to show; a partition; a hold. */
export type Form = 'end' | 'taken' | 'key' | 'endPart' | 'takenPart' | 'hold'
export interface Rows { readonly moved: number, readonly rows: Map<Step, RowRead> }

const key = (steps: readonly Step[]): Uint8Array => { const w = new Writer(32); putSteps(w, steps); return w.copy() }

const row = (r: Reader, form: Form): RowRead => {
  const here = r.u8() === 1
  // A read to show gives no version of a row that is not there.
  const version = here || form !== 'key' ? readPosition(r) : { epoch: 0, seq: 0 }
  return { here, version, value: here ? frozen(readValue(r)) : undefined }
}

const answer = (r: Reader, form: Form): RowRead | Rows => {
  if (form !== 'endPart' && form !== 'takenPart') return row(r, form)
  // The slot's last change (0: something newer waits), then each row by its second step.
  const moved = r.varint()
  const rows = new Map<Step, RowRead>()
  while (r.u8() === 1) {
    const k = readSteps(r)
    const version = readPosition(r)
    rows.set(k[1] as Step, { here: true, version, value: frozen(readValue(r)) })
  }
  return { moved, rows }
}

/** One read in a line call of its own. */
export const readNow = (res: number, form: Form, steps: readonly Step[]): RowRead | Rows => {
  tally.reads++
  return answer(filled(res, { form: 'many', list: [{ form, key: key(steps) }] }), form)
}

/** Reads asked and not yet made, by resource. */
let asked = new Map<number, { readonly form: Form, readonly key: Uint8Array, readonly got: (r: RowRead | Rows) => void }[]>()

/** One read, made with every other that this microtask's code asks: one line call a resource. */
export const readSoon = (res: number, form: Form, steps: readonly Step[], got: (r: RowRead | Rows) => void): void => {
  if (asked.size === 0) queueMicrotask(flush)
  const l = asked.get(res)
  const x = { form, key: key(steps), got }
  if (l === undefined) asked.set(res, [x])
  else l.push(x)
}

const flush = (): void => {
  const all = asked
  asked = new Map()
  for (const [res, list] of all) {
    tally.reads++
    const r = filled(res, { form: 'many', list })
    // Read whole first: what a caller does next may ask again.
    const got = list.map((x) => answer(r, x.form))
    list.forEach((x, i) => { x.got(got[i] as RowRead | Rows) })
  }
}

/** Holds a partition for one step: others' writes to it are told to come again until its hand-in. */
export const holdPart = (res: number, part: Step): void => { tally.holds++; filled(res, { form: 'hold', part: key([part]) }) }

const filled = (res: number, q: Parameters<ReturnType<typeof line>['read']>[1]): Reader => {
  for (;;) {
    const n = line().read(res, q, room)
    if (n > 0) return new Reader(room.slice(0, n))
    if (room.length >= 1 << 28) throw new Error('fero: a sketch read past 256 MB')
    room = new Uint8Array(room.length * 4)
  }
}

/** A read gives a frozen value. */
export const frozen = <T>(v: T): T => {
  if (v !== null && typeof v === 'object' && !(v instanceof Uint8Array)) {
    for (const x of Object.values(v)) frozen(x)
    Object.freeze(v)
  }
  return v
}

/** The value at `path`, undefined where a step leads nowhere. */
export const valueAt = (v: unknown, path: readonly Step[]): unknown => {
  let at = v
  for (const s of path) {
    if (at === null || typeof at !== 'object' || !Object.hasOwn(at, String(s))) return undefined
    at = (at as Record<string, unknown>)[String(s)]
  }
  return at
}

/** `v` with `path` set to `x`, or with `gone` removed: a copy along the path, what it lacks made as `{}`. */
export const withAt = (v: unknown, path: readonly Step[], x: unknown, gone: boolean): unknown => {
  if (path.length === 0) return x
  const [s, ...rest] = path as [Step, ...Step[]]
  const made: unknown = Array.isArray(v) ? [...v] : v !== null && typeof v === 'object' ? { ...v } : {}
  const o = made as Record<string, unknown>
  if (gone && rest.length === 0) delete o[String(s)]
  else o[String(s)] = withAt(o[String(s)], rest, x, gone)
  return made
}

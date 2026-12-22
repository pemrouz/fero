// Room writes (API.md 3.4; spec/SURFACE.md 5.9; `write-surface.5`, its room half). A room is a
// partition of a resource held at depth 2: its rows are the keys of two steps whose first is the
// room's. `room.set(rows)` replaces the room whole: the leader sets each row given and removes
// each other row the room holds. `room.remove()` empties it. Each is one ask, its item a write
// whose more-flags byte is bit 6 (codec/ask.ts), checked and encoded once where it is issued
// (`write-surface.2`), answered one `Ack` of key `[room]` at the commit.
//
// The checks at issue, each refusing with nothing sent: `rows` a plain object (its prototype
// Object's or none), else `bad-arg`; each key a row's key, so `''` and Object.prototype's names
// are `invalid-key`; each row plain data that arrives unchanged, `undefined` among what does not
// (`unencodable`); an op as a row, or inside one, `bad-arg`; one whose ask passes one frame
// `room-too-large`, since its records could never fit a batch either. Options: a room write
// takes no guard, no lifetime and no mark (`if`, `ttl`, `while` and `from` are `bad-arg`), and
// `once` and `timeout` are not built yet, as on any write. Every other way to write a whole room
// is `bad-path` where its key is checked (write.ts's `keyAtIssue`).
//
// No user resource is held at depth 2 yet (spec/SURFACE.md 5.9, the client's room forms, item
// 3): the forms are reached through `depthOf`, which reads write.ts's `DEEP`, a list only tests
// fill.
import { rule } from './rule.ts'
import { Refused } from './codec/num.ts'
import { type AskBody, encodeAskItem } from './codec/ask.ts'
import { type Change, type Step } from './codec/change.ts'
import { FeroError, refused } from './error.ts'
import { isLens } from './lens.ts'
import { holdsOp, isOp } from './op.ts'
import { INHERITED, type Key, type Tally, pastCap, stepOf } from './write.ts'

/** The hint of every other way to write a whole room (`write-surface.5`; 7.3 item 21, the owner's to reword). */
export const ROOM_WAY = 'Write a room with room.set(rows) or room.remove(): a room is replaced or emptied whole.'

/** The hint of a room write too large for a batch (`room-too-large`; 7.3 item 3, the owner's to reword). */
export const ROOM_SIZE = 'Write a smaller room: a room write must fit one batch.'

/** A room write at issue: its key, `[room]`, its change, and its item encoded once. */
export interface RoomAtIssue { key: Key, change: Change, body: AskBody }

/** A step as text, as String gives it; one String cannot read by its type. */
const textOf = (s: unknown): string => {
  try {
    return String(s)
  } catch {
    return `(${typeof s})`
  }
}

/** Whether `v` is a plain object: its prototype Object's or none, and no lens or op. */
const isPlain = (v: unknown): v is Record<string, unknown> => {
  if (v === null || typeof v !== 'object' || isLens(v) || isOp(v)) return false
  const proto: unknown = Object.getPrototypeOf(v)
  return proto === Object.prototype || proto === null
}

/** The options of a room write, checked: null when they pass, else the refusal. */
const optsFault = (resource: string, opts: unknown): FeroError | null => {
  if (opts === undefined) return null
  if (opts === null || typeof opts !== 'object') return refused('bad-arg', resource, { detail: 'options that are not an object' })
  for (const k of Object.keys(opts)) {
    if (k === 'from') {
      // A room write takes no mark (`srchi-marks.15`, its room half). Off, `from` is let through and left unread.
      if (rule('srchi-marks.15', () => true, false)) {
        return refused('bad-arg', resource, { detail: 'a from on a room write', hint: 'Leave from out: a room write takes no mark.' })
      }
      continue
    }
    if (k === 'if' || k === 'ttl' || k === 'while') {
      return refused('bad-arg', resource, { detail: `the option ${k} on a room write`, hint: `Leave ${k} out: a room write takes none.` })
    }
    return refused('bad-arg', resource, { detail: `the option ${k}`, hint: `Leave ${k} out: it is not built yet.` })
  }
  return null
}

/**
 * A room write at issue, `room.set(rows, opts)` (`type` update) or `room.remove(opts)` (remove)
 * on the room `steps`, its one step: its key, change and body, or the refusal at issue.
 */
export const roomAtIssue = (resource: string, steps: readonly unknown[], type: 'update' | 'remove', rows: unknown, opts: unknown, tally: Tally): RoomAtIssue | FeroError => {
  const made = steps.map(stepOf)
  const text = made.map(textOf)
  const o = optsFault(resource, opts)
  if (o !== null) return o
  // The room's step, as `keyAtIssue` checks each step (`write-surface.3`).
  const s = made[0]
  // Defensive: both callers (index.ts's lens host and server/run.ts's) come here only for a lens of one
  // step, so no test reaches this line; it keeps a room write's key one step if a caller changes.
  if (made.length !== 1) return refused('bad-path', resource, { key: text, detail: `a room of ${made.length} steps` })
  if (steps.some((x) => typeof x === 'number' && Math.abs(x) >= 2 ** 53)) return refused('invalid-key', resource, { key: text, detail: 'a number step at or past 2^53' })
  if (typeof s !== 'string' && typeof s !== 'number') return refused('invalid-key', resource, { key: text, detail: `a step of ${typeof s}` })
  if (s === '' || (typeof s === 'string' && INHERITED.has(s))) return refused('invalid-key', resource, { key: text, detail: s === '' ? 'an empty step' : `the step ${s}` })
  if (type === 'update') {
    if (!isPlain(rows)) {
      return refused('bad-arg', resource, { key: text, detail: 'room.set of a value that is not a plain object', hint: 'Give room.set one object of the rows: room.set({ [key]: row }).' })
    }
    for (const k of Object.keys(rows)) {
      if (k === '' || INHERITED.has(k)) return refused('invalid-key', resource, { key: [...text, k], detail: k === '' ? 'a row of an empty key' : `the row key ${k}` })
      const row = rows[k]
      if (row === undefined) return refused('unencodable', resource, { key: [...text, k], detail: 'a row that is undefined' })
      if (holdsOp(row)) return refused('bad-arg', resource, { key: [...text, k], detail: 'an op in a room\'s row', hint: 'Give each row as plain data: a room write takes no op.' })
      if (isLens(row)) return refused('unencodable', resource, { key: [...text, k], detail: 'a lens as a row' })
    }
  }
  const change: Change = { type, rows: made as Step[], path: [], at: null, value: type === 'remove' ? undefined : rows }
  let body: AskBody
  try {
    tally.encodes++
    body = encodeAskItem({ kind: 'write', write: { change, guard: { kind: 'none' }, marked: false, room: true } })
  } catch (e) {
    if (!(e instanceof Refused)) throw e
    return refused('unencodable', resource, { key: text, detail: e.message })
  }
  if (pastCap(resource, 2, body.bytes.length)) {
    return refused('room-too-large', resource, { key: text, detail: `a room write of ${body.bytes.length} bytes, past one frame with its head`, hint: ROOM_SIZE })
  }
  return { key: { rows: made as Step[], path: [], text }, change, body }
}

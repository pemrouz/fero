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
// `once` is not built yet, as on any write; its `timeout` is a write's. Every other way to write a whole room
// is `bad-path` where its key is checked (key.ts's `keyAtIssue`).
//
// No user resource is held at depth 2 yet (spec/SURFACE.md 5.9, the client's room forms, item
// 3): the forms are reached through `depthOf`, which reads key.ts's `DEEP`, a list only tests
// fill.
import { Refused } from './codec/num.ts'
import { type AskBody, encodeAskItem } from './codec/ask.ts'
import { type Change, type Step } from './codec/change.ts'
import { FeroError, refused } from './error.ts'
import { isLens, isPlainObject } from './lens.ts'
import { holdsOp } from './change.ts'
import { isOp } from './op.ts'
import { type Key, badStep, stepFault, stepOf, textOf } from './key.ts'
import { pastCap } from './size.ts'
import { type Tally, timeoutAlone } from './write.ts'

/** The hint of a room write too large for a batch (`room-too-large`; 7.3 item 3, the owner's to reword). */
export const ROOM_SIZE = 'Write a smaller room: a room write must fit one batch.'

/** A room write at issue: its key, `[room]`, its item encoded once, and its `timeout`. */
export interface RoomAtIssue { key: Key, body: AskBody, timeout?: number }

/** The options of a write that no room write takes. */
const NEVER = ['if', 'ttl', 'while']

/** Whether `v` is a plain object and no op (a lens is a function, so never one). */
const isPlain = (v: unknown): v is Record<string, unknown> => isPlainObject(v) && !isOp(v)

/**
 * A room write at issue, `room.set(rows, opts)` (`type` update) or `room.remove(opts)` (remove)
 * on the room `steps`, its one step: its key and body, or the refusal at issue.
 */
export const roomAtIssue = (resource: string, steps: readonly unknown[], type: 'update' | 'remove', rows: unknown, opts: unknown, tally: Tally): RoomAtIssue | FeroError => {
  const made = steps.map(stepOf)
  const text = made.map(textOf)
  const timeout = timeoutAlone(resource, opts, 'a room write', NEVER)
  if (timeout instanceof FeroError) return timeout
  // Defensive: both callers (index.ts's lens host and server/handler/ctx.ts's) come here only for a lens of one
  // step, so no test reaches this line; it keeps a room write's key one step if a caller changes.
  if (made.length !== 1) return refused('bad-path', resource, { key: text, detail: `a room of ${made.length} steps` })
  const bad = stepFault(resource, steps, made, text)
  if (bad !== null) return bad
  if (type === 'update') {
    if (!isPlain(rows)) {
      return refused('bad-arg', resource, { key: text, detail: 'room.set of a value that is not a plain object', hint: 'Give room.set one object of the rows: room.set({ [key]: row }).' })
    }
    for (const k of Object.keys(rows)) {
      if (badStep(k)) return refused('invalid-key', resource, { key: [...text, k], detail: k === '' ? 'a row of an empty key' : `the row key ${k}` })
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
  return { key: { rows: made as Step[], path: [], text }, body, ...(timeout === undefined ? {} : { timeout }) }
}

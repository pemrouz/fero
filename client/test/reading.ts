// What the tests of the reads share: the keys, a script with `orders` open, a server's records and
// frames made by hand, and a callback that keeps what it is told.
import assert from 'node:assert/strict'
import { Reader, Writer } from '../src/codec/num.ts'
import { type Cursor, type Place, type SlotAt, readCursor } from '../src/codec/cursor.ts'
import { WHOLE } from '../src/codec/flow.ts'
import { type LogRecord } from '../src/codec/record.ts'
import { slotOfText } from '../src/codec/slot.ts'
import { putValue } from '../src/codec/value.ts'
import { type ServerSub, Script, groupOfSlot, keyIn, opened, settle, type Any } from './script.ts'

/** Three keys of group 0. */
export const K = keyIn(0)
export const J = keyIn(0, 1)
export const M = keyIn(0, 2)
/** A key of group 1. */
export const X = keyIn(1)
export const slot = slotOfText
export const NONE = new Uint8Array(0)

/** A script with `orders` open, with no linger, and with `hold` its hold as a size. */
export const start = async (hold?: string, linger = 0): Promise<{ s: Script, f: Any }> => {
  const s = new Script()
  const f = await opened(s, 'orders', { hosts: ['a', 'b', 'c'], linger: { ms: linger }, hold } as Any)
  return { s, f }
}

/** The messages the script has put go to the client; its drains and callbacks run. */
export const go = async (s: Script): Promise<void> => {
  s.flush()
  await settle()
}

/** The latest SUB of a whole resource's group `g`. */
export const whole = (s: Script, g: number): ServerSub => {
  const x = s.subs.filter((y) => y.sub.selector === WHOLE && y.sub.group === g).at(-1)
  assert.ok(x !== undefined, `no SUB of group ${g}`)
  return x
}

/** The latest SUB of selector `sel` for `key`. */
export const subOf = (s: Script, sel: number, key: string): ServerSub => {
  const x = s.subs.filter((y) => y.sub.selector === sel && y.sub.key?.[0] === key).at(-1)
  assert.ok(x !== undefined, `no SUB of selector ${sel} for ${key}`)
  return x
}

/** Whether a SUB goes from a place, so the server may resume it with no picture. */
export const placed = (x: ServerSub): boolean => x.sub.cursor.length > 0 || x.sub.at !== undefined

/** A cursor's text, read back. */
export const cursorOf = (text: string): Cursor => readCursor(new Reader(new Uint8Array(Buffer.from(text, 'base64url'))))

/** The sequence that slots, or a row's cursor, name for `s`, if any. */
export const seqIn = (place: readonly SlotAt[] | Place, s: number): number | undefined => ('slot' in place ? [place] : place as readonly SlotAt[]).find((x) => x.slot === s)?.at.seq

/** The entry of each group's log that a whole's cursor names, by its index. */
export const entriesIn = (text: string): number[] => {
  const { place } = cursorOf(text)
  assert.ok(!('slot' in place), 'a row\'s cursor')
  return place.map((x) => x.index)
}

/** A callback that keeps what it is handed. */
export const keeper = (): { fn: (v: unknown, c: Any) => void, got: { v: unknown, c: Any }[] } => {
  const got: { v: unknown, c: Any }[] = []
  return { fn: (v, c) => { got.push({ v: JSON.parse(JSON.stringify(v ?? null)), c }) }, got }
}

/** A change record of `key` at `seq`. */
export const change = (key: string, seq: number, value: unknown, path: string[] = []): LogRecord =>
  ({ seq, more: NONE, body: { kind: 'change', numbers: { stream: 1n, number: seq, floor: 0 }, change: { type: 'update', rows: [key], path, at: null, value } }, tail: NONE })

/** A DELTA of one run on `ss`'s link, its slots touched given. */
export const deltaOn = (s: Script, ss: ServerSub, touched: [number, number][], records: LogRecord[], step = 1): void => {
  s.delta(ss.link, { sub: ss.sub.sub, touched: touched.map(([sl, seq]) => ({ slot: sl, at: { epoch: 0, seq } })), runs: [{ timeStep: step, records }] })
}

/** A whole resource's slots in group `g` that something was written to, each at the book's sequence but those given. */
export const placeOf = (s: Script, g: number, at: Record<number, number> = {}): { slot: number, at: { epoch: number, seq: number } }[] => {
  const out = []
  for (let sl = 0; sl < 4096; sl++) {
    const seq = at[sl] ?? s.book().seq.get(sl) ?? 0
    if (groupOfSlot(sl) === g && seq > 0) out.push({ slot: sl, at: { epoch: 0, seq } })
  }
  return out
}

/** A value's bytes, as a row's bytes hold it (SHAPES 4). */
export const valueBytes = (v: unknown): Uint8Array => {
  const w = new Writer(64)
  putValue(w, v)
  return w.copy()
}

/** A view's rows as a plain object. */
export const plain = (v: unknown): unknown => JSON.parse(JSON.stringify(v))

/** One slot's place. */
export const at = (sl: number, seq: number, epoch = 0): { slot: number, at: { epoch: number, seq: number } } => ({ slot: sl, at: { epoch, seq } })

/** Whether the run switched a rule off itself (RULE_OFF, tools/bite.mjs): it stays off for the
 * file, so a test that switches one off for itself skips. */
export const ruleRun = (t: { skip: (m: string) => void }): boolean => {
  if ((process.env.RULE_OFF ?? '') === '') return false
  t.skip('a rule is off for the run')
  return true
}

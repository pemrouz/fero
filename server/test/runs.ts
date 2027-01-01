// The rig of the tests of a method's calls: a main thread on a scripted line, `orders` opened with
// methods, a call on the root or on a row taken in a turn, and what each hands down read short.
import { fero, type ServerOpened } from '../open.ts'
import type { Main } from '../main.ts'
import { ANSWERS, CALL, LEADERSHIP, OPENED } from '../items.ts'
import type { Asked } from './asks.ts'
import type { Own, RootEnd } from './entries.ts'
import { answer, answerItem, aroundMain, callItem, leadership, opened, settle, take, type Script } from './stub.ts'
import { Client } from '../../client/src/client.ts'
import { DONE } from '../../client/src/codec/code.ts'
import { slotOfStep } from '../../client/src/codec/slot.ts'
import { FeroError } from '../../client/src/error.ts'
import { layout } from '../../client/test/script.ts'
import { type CheckAnswer, GROUPED, ROWS } from '../../client/src/codec/answer.ts'

/** A row step whose slot is in group `g` of the stub's layout, split at slot 2,048. */
const rowOf = (g: number, from = 0): string => {
  for (let k = from; ; k++) if ((slotOfStep(`p${k}`) >= 2048 ? 1 : 0) === g) return `p${k}`
}
export const P0 = rowOf(0)
export const P1 = rowOf(1)
/** Another row of P0's group. */
export const Q0 = rowOf(0, Number(P0.slice(1)) + 1)

/** A main thread with its client, around `fn`. */
export const withMain = (fn: (line: Script, m: Main) => Promise<void>): Promise<void> =>
  aroundMain({ client: (o) => new Client({ ...o, project: 'shop', lease: false }) }, fn)

/** `handlers` as a table's methods, each called anywhere. */
export const anywhere = (handlers: object): Record<string, { at: 'any', run: (arg: any, ctx: any) => unknown }> =>
  Object.fromEntries(Object.entries(handlers).map(([k, run]) => [k, { at: 'any', run }]))

/** `orders` opened with `handlers`, held, its rows in groups or not, and its group `g` led in term 1. */
export const open = async (line: Script, m: Main, handlers: object | undefined, g = 0, rows: true | 'grouped' = true): Promise<ServerOpened> => {
  const p = fero('orders', { server: true, rows, ...(handlers === undefined ? {} : { methods: anywhere(handlers) }) })
  line.takes.push(take([LEADERSHIP, leadership(g, true, 1)], [OPENED, opened(1, rows === true ? ROWS : GROUPED)]))
  m.turn()
  return await p as ServerOpened
}

/** One call up on link 9, ask `ask`, of `method` with `arg` on the root, taken in a turn, and its microtasks run. */
export const call = async (line: Script, m: Main, ask: number, method: string, arg: unknown = null): Promise<void> => {
  line.takes.push(take([CALL, callItem(9, ask, method, arg, [], [])]))
  m.turn()
  await settle()
}

/** The same on `[row, ...path]`, a step; gives what it asked so far. */
export const on = async (line: Script, m: Main, ask: number, method: string, arg: unknown = null, path: string[] = [], row = P0): Promise<Asked[]> => {
  const from = line.judge.calls.length
  line.takes.push(take([CALL, callItem(9, ask, method, arg, [row], path)]))
  m.turn()
  await settle()
  return line.judge.calls.slice(from).flat()
}

/** A question, short: a look with its reads, or how it ends; then its writes, each its path and its value. */
export const asked = (q: Asked): unknown[] => [
  ...(q.end === null ? ['look', q.reads.map((r) => (r.room ? 'room' : ['row', ...r.path].join('.')))] : q.end.code === 0 ? ['ended', q.end.value] : [q.end.code, q.end.value]),
  ...q.writes.map((w) => [w.change.path.join('.'), w.change.value]),
]

/** The end of the main thread's step: the root calls' ends made in it. */
export const finish = (line: Script, m: Main): RootEnd[] => {
  const from = line.calls.length
  m.finish()
  return line.calls.slice(from).flatMap((c) => (c.call === 'handIn' ? c.ends : []))
}

/** A root call's end, short. */
export const brief = (h: RootEnd): unknown => h.outcome.kind === 'refused' ? [h.outcome.code, h.outcome.reason] : [h.outcome.kind, h.outcome.kind === 'ended' ? h.outcome.value : null]

/** The same, with the own asks made in it. */
export const step = (line: Script, m: Main): { ends: RootEnd[], own: Own[] } => {
  const from = line.calls.length
  m.finish()
  const calls = line.calls.slice(from)
  return { ends: calls.flatMap((c) => (c.call === 'handIn' ? c.ends : [])), own: calls.flatMap((c) => (c.call === 'handIn' ? c.own : [])) }
}

/** A turn that answers own asks: a hint with the layout, `orders` in groups or not; a write done at a version, a call done with `result`. */
export const answerOwn = async (line: Script, m: Main, asks: Own[], result: unknown = null, grouped = false): Promise<void> => {
  line.takes.push(take(...asks.map((o): [number, Uint8Array] => {
    const a = o.ask
    const more = a.kind === 'hint' ? { check: { ...layout(), shape: grouped && a.check?.name === 'orders' ? GROUPED : ROWS } as CheckAnswer } : a.kind === 'call' ? { result: { value: result } } : { version: { epoch: 0, seq: 1 + a.ask } }
    return [ANSWERS, answerItem(0, answer(a.ask, DONE, more))]
  })))
  m.turn()
  await settle()
}

/** Steps, each answering what the one before asked, until one asks nothing: the root calls' ends, and the asks made but the hints. */
export const drive = async (line: Script, m: Main): Promise<{ ends: RootEnd[], own: Own[] }> => {
  const ends: RootEnd[] = [], own: Own[] = []
  for (;;) {
    const s = step(line, m)
    ends.push(...s.ends)
    own.push(...s.own.filter((o) => o.ask.kind !== 'hint'))
    if (s.own.length === 0) return { ends, own }
    m.begin()
    await answerOwn(line, m, s.own)
  }
}

/** An own write's row, or null for any other ask. */
export const rowOfOwn = (o: Own): unknown => (o.ask.item?.kind === 'write' ? o.ask.item.write.change.rows[0] : null)

/** A read's, a write's or a call's error by its code and outcome. */
export const code = (x: unknown): string => (x instanceof FeroError ? `${x.code} ${x.outcome}` : x instanceof Error ? `error: ${x.message}` : String(x))

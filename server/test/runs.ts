// The rig of J-run (run.test.ts) and of the tests of a run's steps: a main thread on a scripted line,
// `orders` opened with methods, a call taken in a turn, and a step's hand-ins read short.
import { fero, type ServerOpened } from '../open.ts'
import type { Main } from '../main.ts'
import { ANSWERS, CALL, LEADERSHIP, OPENED } from '../items.ts'
import type { Hand, Own } from './hands.ts'
import { answer, answerItem, aroundMain, callItem, leadership, opened, settle, take, type Script } from './stub.ts'
import { Client } from '../../client/src/client.ts'
import { CONFLICT, DONE, FENCED } from '../../client/src/codec/code.ts'
import { slotOfStep } from '../../client/src/codec/slot.ts'
import { FeroError } from '../../client/src/error.ts'
import { layout } from '../../client/test/script.ts'

/** A row step whose slot is in group `g` of the stub's layout, split at slot 2,048. */
const rowOf = (g: number, from = 0): string => {
  for (let k = from; ; k++) if ((slotOfStep(`p${k}`) >= 2048 ? 1 : 0) === g) return `p${k}`
}
export const P0 = rowOf(0)
export const P1 = rowOf(1)

/** A main thread with its client, around `fn`. */
export const withMain = (fn: (line: Script, m: Main) => Promise<void>): Promise<void> =>
  aroundMain({ client: (o) => new Client({ ...o, project: 'shop', lease: false }) }, fn)

/** `handlers` as a table's methods, each called anywhere. */
export const anywhere = (handlers: object): Record<string, unknown> =>
  Object.fromEntries(Object.entries(handlers).map(([k, run]) => [k, { at: 'any', run }]))

/** `orders` opened with `handlers`, held, and its group `g` led in term 1. */
export const open = async (line: Script, m: Main, handlers: object | undefined, g = 0): Promise<ServerOpened> => {
  const p = fero('orders', { server: true, ...(handlers === undefined ? {} : { methods: anywhere(handlers) }) })
  line.takes.push(take([LEADERSHIP, leadership(g, true, 1)], [OPENED, opened(1)]))
  m.turn()
  return await p as ServerOpened
}

/** One call up on link 9, ask `ask`, of `method` with `arg` on `[row, ...path]`, taken in a turn, and its microtasks run. */
export const call = async (line: Script, m: Main, ask: number, method: string, arg: unknown, row = P0, path: string[] = []): Promise<void> => {
  line.takes.push(take([CALL, callItem(9, ask, method, arg, [row], path)]))
  m.turn()
  await settle()
}

/** The step's end: the runs' hand-ins made in it. */
export const finish = (line: Script, m: Main): Hand[] => {
  const from = line.calls.length
  m.finish()
  return line.calls.slice(from).flatMap((c) => (c.call === 'handIn' ? c.hands : []))
}

/** A hand-in, short: its outcome and its changes' numbers and values. */
export const brief = (h: Hand): unknown => [
  h.outcome.kind === 'goes' ? 'goes' : h.outcome.kind === 'ended' ? ['ended', h.outcome.value] : ['refused', h.outcome.code, h.outcome.reason],
  h.changes.map((c) => [c.number, c.write.change.rows, c.write.change.path, c.write.change.value]),
]

/** A turn that takes a kind 9 item for write `number` of the call `ask` on link 9. */
export const answerWrite = async (line: Script, m: Main, ask: number, number: number, c = DONE, seq = 1): Promise<void> => {
  const more = c === DONE ? { version: { epoch: 0, seq } } : c === CONFLICT || c === FENCED ? { current: { epoch: 0, seq } } : {}
  line.takes.push(take([ANSWERS, answerItem(9, answer(ask, c, more), ask, number)]))
  m.turn()
  await settle()
}

/** The step's end: the runs' hand-ins and the own asks made in it. */
export const step = (line: Script, m: Main): { hands: Hand[], own: Own[] } => {
  const from = line.calls.length
  m.finish()
  const calls = line.calls.slice(from)
  return { hands: calls.flatMap((c) => (c.call === 'handIn' ? c.hands : [])), own: calls.flatMap((c) => (c.call === 'handIn' ? c.own : [])) }
}

/** A turn that answers own asks: a hint with the layout, a write done at a version, a call done with `result`. */
export const answerOwn = async (line: Script, m: Main, asks: Own[], result: unknown = null): Promise<void> => {
  line.takes.push(take(...asks.map((o): [number, Uint8Array] => {
    const a = o.ask
    const more = a.kind === 'hint' ? { check: layout() } : a.kind === 'call' ? { result: { value: result } } : { version: { epoch: 0, seq: 1 + a.ask } }
    return [ANSWERS, answerItem(0, answer(a.ask, DONE, more))]
  })))
  m.turn()
  await settle()
}

/** An own write's row, or null for any other ask. */
export const rowOfOwn = (o: Own): unknown => (o.ask.item?.kind === 'write' ? o.ask.item.write.change.rows[0] : null)

/** A read's, a write's or a call's error by its code and outcome. */
export const code = (x: unknown): string => (x instanceof FeroError ? `${x.code} ${x.outcome}` : x instanceof Error ? `error: ${x.message}` : String(x))

// How a call ends when app code gives it something odd, on a scripted line (server/DESIGN.md 2.9,
// "How a run ends"): what a handler throws or returns is never a fault of the main thread's.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fero, type ServerOpened } from '../open.ts'
import type { Main } from '../main.ts'
import { CALL, LEADERSHIP, OPENED } from '../items.ts'
import { aroundMain, callItem, leadership, opened, settle, take, type Script } from './stub.ts'
import { anywhere } from './runs.ts'
import { THREW } from '../../client/src/codec/code.ts'
import { refused } from '../../client/src/error.ts'
import { slotOfStep } from '../../client/src/codec/slot.ts'

/** A row in group 0, which the stub's layout gives the slots below 2,048. */
const ROW = ['p0', 'p1', 'p2', 'p3', 'p4', 'p5'].find((k) => slotOfStep(k) < 2048) as string

/** `orders` opened with `methods`, its group 0 led. */
const open = async (line: Script, m: Main, methods: object): Promise<ServerOpened> => {
  const p = fero('orders', { server: true, methods: anywhere(methods) })
  line.takes.push(take([LEADERSHIP, leadership(0, true, 1)], [OPENED, opened(1)]))
  m.turn()
  return await p as ServerOpened
}

/** One step whose turn takes `item`. */
const step = async (line: Script, m: Main, item: [number, Uint8Array]): Promise<void> => {
  line.takes.push(take(item))
  m.turn()
  await settle()
  m.finish()
}

const boom = (): never => { throw new Error('boom') }

/** What a handler does, then its end's code and reason. */
const ENDS: readonly [string, () => unknown, number, unknown][] = [
  ['an error whose text is cut inside a character', () => { throw new Error('no item \u{1F600}'.slice(0, -1)) }, THREW, 'no item \ufffd'],
  ['a FeroError whose reason is cut so', () => { throw refused('threw', 'orders', { reason: '\ud83d' }) }, THREW, '\ufffd'],
  ['a write\'s `unknown` let through, which is no code of a call that ran', () => { throw refused('unknown', 'orders', { reason: 'lost' }) }, THREW, 'lost'],
  ['a text thrown, cut so', () => { throw '\ude00 left' }, THREW, '\ufffd left'],
  ['a whole character', () => { throw new Error('no item \u{1F600}') }, THREW, 'no item \u{1F600}'],
  ['an error whose message has no form', () => { throw Object.assign(new Error('x'), { message: new Map() }) }, THREW, ''],
  ['an error whose message throws when read', () => { throw Object.defineProperty(new Error('x'), 'message', { get: boom }) }, THREW, '(object)'],
  ['a value whose then throws when read', () => ({ get then() { return boom() } }), THREW, 'boom'],
  ['a value whose field throws when read', () => ({ get a() { return boom() } }), THREW, 'the return value: boom'],
]

test('whatever a handler throws or returns, its call ends as the kernel reads: a root call\'s in an entry of call 1, a step\'s in a question of call 10 (methods.10, fault.1)', async () => {
  for (const [what, end, code, reason] of ENDS) {
    for (const rows of [[], [ROW]]) {
      await aroundMain({}, async (line, m) => {
        await open(line, m, { end })
        await assert.doesNotReject(step(line, m, [CALL, callItem(9, 1, 'end', null, rows)]), what)
        const [h] = line.ends(), q = line.judge.calls[0]?.[0]
        const got = rows.length === 0 ? h?.outcome.kind === 'refused' && [h.outcome.code, h.outcome.reason] : [q?.end?.code, q?.end?.value]
        assert.deepEqual(got, [code, reason], `${what}, on ${rows.length === 0 ? 'the root' : 'a row'}`)
      })
    }
  }
})

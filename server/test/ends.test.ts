// How a run ends when app code gives it something odd, on a scripted line (server/DESIGN.md 2.9,
// "How a run ends"; "A loss, a close, and late writes"): what a handler throws or returns is never
// a fault of the main thread's, and nor is an answer that comes for a run its close ended.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fero, type ServerOpened } from '../open.ts'
import type { Main } from '../main.ts'
import { ANSWERS, CALL, LEADERSHIP, OPENED } from '../items.ts'
import type { Ctx } from '../handler/run.ts'
import { answer, answerItem, aroundMain, callItem, leadership, opened, outcome, settle, take, type Script } from './stub.ts'
import { anywhere } from './runs.ts'
import { DONE, THREW } from '../../client/src/codec/code.ts'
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

/** What a handler does, then its end's code and reason; a null reason is not looked at. */
const ENDS: readonly [string, () => unknown, number, unknown][] = [
  ['an error whose text is cut inside a character', () => { throw new Error('no item \u{1F600}'.slice(0, -1)) }, THREW, 'no item \ufffd'],
  ['a FeroError whose reason is cut so', () => { throw refused('threw', 'orders', { reason: '\ud83d' }) }, THREW, '\ufffd'],
  ['a text thrown, cut so', () => { throw '\ude00 left' }, THREW, '\ufffd left'],
  ['a whole character', () => { throw new Error('no item \u{1F600}') }, THREW, 'no item \u{1F600}'],
  ['an error whose message has no form', () => { throw Object.assign(new Error('x'), { message: new Map() }) }, THREW, ''],
  ['an error whose message throws when read', () => { throw Object.defineProperty(new Error('x'), 'message', { get: boom }) }, THREW, '(object)'],
  ['a value whose then throws when read', () => ({ get then() { return boom() } }), THREW, 'boom'],
  ['a value whose field throws when read', () => ({ get a() { return boom() } }), THREW, 'the return value: boom'],
]

test('whatever a handler throws or returns, its call ends in a hand-in the kernel reads (methods.10, fault.1)', async () => {
  for (const [what, end, code, reason] of ENDS) {
    await aroundMain({}, async (line, m) => {
      await open(line, m, { end })
      await assert.doesNotReject(step(line, m, [CALL, callItem(9, 1, 'end', null, [ROW])]), what)
      const [h] = line.hands()
      assert.ok(h?.outcome.kind === 'refused', what)
      assert.equal(h.outcome.code, code, what)
      if (reason !== null) assert.equal(h.outcome.reason, reason, what)
    })
  }
})

test('a kind 9 gathered before a close, for a write of a run the close ended, is passed over however late; one for a run never made is Node\'s fault', async () => {
  await aroundMain({}, async (line, m) => {
    let w: PromiseLike<unknown> | null = null
    const o = await open(line, m, {
      hold(_: unknown, ctx: Ctx) {
        w = (ctx.at as { set(v: unknown): PromiseLike<unknown> }).set(1)
        return new Promise(() => {})
      },
    })
    await step(line, m, [CALL, callItem(9, 1, 'hold', null, [ROW])])
    assert.equal(line.hands().length, 1)
    assert.equal(await o.close(), true)
    assert.match(String(await outcome(w!)), /unknown/)
    const said = (link: number): [number, Uint8Array] => [ANSWERS, answerItem(link, answer(1, DONE, { version: { epoch: 0, seq: 1 } }), 1, 1)]
    // The group's thread gathers by itself: turns with others' items may pass first (server/DESIGN.md 2.7).
    for (let i = 0; i < 3; i++) m.turn()
    await step(line, m, said(9))
    await assert.rejects(step(line, m, said(10)), /which no run of this life holds/)
  })
})

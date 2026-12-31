// D4's server half (spec/METHODS.md pick 5): what a handler asked and never read, a write of its
// run's own group, handed in, and one of the other, an own ask; and a server's own write. Each
// that failed is one line a second later, by the main thread's steps; the run ends with its value.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import type { Main } from '../main.ts'
import { ANSWERS } from '../items.ts'
import type { Ctx } from '../handler/run.ts'
import type { Own } from './hands.ts'
import { answer, answerItem, aroundMain, settle, take, type Script } from './stub.ts'
import { answerWrite, call, finish, open, P0, P1 } from './runs.ts'
import { Client } from '../../client/src/client.ts'
import { CONFLICT, DONE } from '../../client/src/codec/code.ts'
import { type Handle } from '../../client/src/handle.ts'
import { UNREAD_MS } from '../../client/src/unread.ts'
import { layout } from '../../client/test/script.ts'

/** A main thread, its clock and what it said, around `fn`. */
const withSaid = (fn: (x: { line: Script, m: Main, said: string[], pass: (ms: number) => void }) => Promise<void>): Promise<void> => {
  let t = 1_000
  const said: string[] = []
  return aroundMain({ now: () => t, say: (l) => { said.push(l) }, client: (o) => new Client({ ...o, project: 'shop', lease: false }) }, (line, m) =>
    fn({ line, m, said, pass: (ms) => { t += ms; m.begin() } }))
}

/** The own asks a step's end hands in. */
const own = (line: Script, m: Main): Own[] => {
  const from = line.calls.length
  m.finish()
  return line.calls.slice(from).flatMap((c) => (c.call === 'handIn' ? c.own : []))
}

/** A turn that answers own asks: a hint with the layout, a write or a call `code`. */
const answerOwn = async (line: Script, m: Main, asks: Own[], code: number): Promise<void> => {
  line.takes.push(take(...asks.map(({ ask: a }): [number, Uint8Array] =>
    [ANSWERS, answerItem(0, answer(a.ask, a.kind === 'hint' ? DONE : code, a.kind === 'hint' ? { check: layout() } : { current: { epoch: 0, seq: 1 } }))])))
  m.turn()
  await settle()
}

const head = (l: string): string => l.replace(/^fero: (.*?) failed and nothing read its answer: (\S+) \((\w+)\).*$/, '$1: $2 $3')

test('a handler\'s write of its own group that is refused and never read is one line, and the run ends with its value (error-shape.2)', async () => {
  await withSaid(async ({ line, m, said, pass }) => {
    const handlers = { place: async (_: unknown, { at }: Ctx) => { (at as Any).set(1); (at as Any).n = 2; await new Promise(() => {}) }, read: async (_: unknown, { at }: Ctx) => { try { await (at as Any).set(1) } catch { /* read */ } return 'kept' } }
    await open(line, m, handlers)
    await call(line, m, 1, 'place', null)
    finish(line, m)
    await answerWrite(line, m, 1, 1, CONFLICT)
    assert.equal(m.due(), 1_000 + UNREAD_MS, 'the shell is told when to step')
    pass(UNREAD_MS - 1)
    assert.deepEqual(said, [])
    pass(1)
    assert.deepEqual(said.map(head), [`set() on orders/${P0}: conflict refused`])
    await call(line, m, 2, 'read', null)
    finish(line, m)
    await answerWrite(line, m, 2, 1, CONFLICT)
    pass(UNREAD_MS)
    assert.equal(said.length, 1, 'one that is read is not said')
    const [h] = finish(line, m)
    assert.deepEqual(h?.outcome.kind === 'ended' ? h.outcome.value : h?.outcome, 'kept')
  })
})

test('an assignment in a handler that is refused is said at the next step; a touch and a batch are named', async () => {
  await withSaid(async ({ line, m, said, pass }) => {
    await open(line, m, { place: async (_: unknown, { at, batch }: Ctx) => { (at as Any).n = 2; (at as Any).touch(); void batch(1 as never); await new Promise(() => {}) } })
    await call(line, m, 1, 'place', null)
    finish(line, m)
    await answerWrite(line, m, 1, 1, CONFLICT)
    pass(0)
    assert.deepEqual(said.map(head), [`set() on orders/${P0}/n: conflict refused`])
    await answerWrite(line, m, 1, 2, 15)
    pass(UNREAD_MS)
    assert.deepEqual(said.slice(1).map(head), ['batch() on orders: bad-arg refused', `touch() on orders/${P0}: absent-row refused`])
  })
})

test('a handler\'s ask to the other group, a write and a call, and a server\'s own write, refused and never read, are said too', async () => {
  await withSaid(async ({ line, m, said, pass }) => {
    const h = await open(line, m, { place: async (_: unknown, { data }: Ctx) => { (data as Any)[P1].set(1); (data as Any)[P1].add(2); await new Promise(() => {}) } })
    await call(line, m, 1, 'place', null)
    h.remove([P1, 'x'])
    await answerOwn(line, m, own(line, m), CONFLICT)
    const asks = own(line, m)
    assert.equal(asks.length, 3)
    await answerOwn(line, m, asks, CONFLICT)
    pass(UNREAD_MS)
    assert.deepEqual(said.map(head).sort(), [`add() on orders/${P1}: conflict refused`, `remove() on orders/${P1}/x: conflict refused`, `set() on orders/${P1}: conflict refused`])
  })
})

test('a throw of a handler\'s own that its write\'s reader makes is the run\'s, not a line', async () => {
  await withSaid(async ({ line, m, said, pass }) => {
    let w: Handle<unknown> | null = null
    await open(line, m, { place: async (_: unknown, { at }: Ctx) => { w = (at as Any).set(1) as Handle<unknown>; await w } })
    await call(line, m, 1, 'place', null)
    finish(line, m)
    await answerWrite(line, m, 1, 1, CONFLICT)
    pass(UNREAD_MS)
    assert.deepEqual(said, [])
    assert.equal(finish(line, m)[0]?.outcome.kind, 'refused')
  })
})

type Any = any // eslint-disable-line @typescript-eslint/no-explicit-any

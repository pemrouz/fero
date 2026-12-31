// D4's server half (spec/METHODS.md pick 5): what a root call's handler asked and never read, a write
// or a call, and a server's own write. Each that failed is one line a second later, by the main
// thread's steps; the run ends with its value. A step's ends its call (step.test.ts).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import type { Main } from '../main.ts'
import { ANSWERS } from '../items.ts'
import type { Ctx } from '../../client/src/types.ts'
import type { Own } from './entries.ts'
import { answer, answerItem, aroundMain, settle, take, type Script } from './stub.ts'
import { brief, call, finish, open, P0, P1 } from './runs.ts'
import { Client } from '../../client/src/client.ts'
import { CONFLICT, DONE } from '../../client/src/codec/code.ts'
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

test('a root call\'s write that is refused and never read is one line a second later, an assignment\'s at the next step, and the run ends with its value (error-shape.2)', async () => {
  await withSaid(async ({ line, m, said, pass }) => {
    await open(line, m, {
      place: (_: unknown, { data }: Ctx) => { (data as Any)[P0].set(1); return 'kept' },
      assign: (_: unknown, { data }: Ctx) => { (data as Any)[P0].n = 2 },
      read: async (_: unknown, { data }: Ctx) => { try { await (data as Any)[P0].set(1) } catch { /* read */ } },
      bulk: async (_: unknown, { batch }: Ctx) => { void batch(1 as never); await new Promise(() => {}) },
    })
    const ends = async (ask: number, method: string): Promise<unknown[]> => {
      await call(line, m, ask, method)
      let asks = own(line, m)
      if (asks.some((o) => o.ask.kind === 'hint')) { await answerOwn(line, m, asks, CONFLICT); asks = own(line, m) }
      await answerOwn(line, m, asks, CONFLICT)
      return finish(line, m).map(brief)
    }
    assert.deepEqual(await ends(1, 'place'), [['ended', 'kept']])
    assert.equal(m.due(), 1_000 + UNREAD_MS, 'the shell is told when to step')
    pass(UNREAD_MS - 1)
    assert.deepEqual(said, [])
    pass(1)
    assert.deepEqual(said.splice(0).map(head), [`set() on orders/${P0}: conflict refused`])
    await ends(2, 'assign')
    pass(0)
    assert.deepEqual(said.splice(0).map(head), [`set() on orders/${P0}/n: conflict refused`])
    await ends(3, 'read')
    pass(UNREAD_MS)
    assert.deepEqual(said, [], 'one that is read is not said')
    await call(line, m, 4, 'bulk')
    pass(UNREAD_MS)
    assert.deepEqual(said.map(head), ['batch() on orders: bad-arg refused'])
  })
})

test('a handler\'s write and its call, and a server\'s own write, refused and never read, are said too', async () => {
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

type Any = any // eslint-disable-line @typescript-eslint/no-explicit-any

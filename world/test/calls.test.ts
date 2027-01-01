// The replay of one method call (spec/RECORDER.md 2.8): world/calls.ts and the runner's
// `call-replay` monitor. A green `methods` seed's every call replays the same, in the runner and
// again from its trace; a handler changed is named by the item it changes, a row each: a `stamp`
// that counts its calls names its write, a `boom` that throws another text its end, an `add` that
// reads the row once less its question, a `spread` that writes another value its own ask, a `look`
// that asks a time or a row its run did not, that.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import type { Ctx } from '../../client/src/types.ts'
import type { Handler } from '../../server/handler/ctx.ts'
import { readArgs } from '../options.ts'
import { Runner } from '../runner.ts'
import { type CallsResult, type Tables, heldOf, replayCalls, worldTables } from '../calls.ts'
import type { At } from '../server-app.ts'
import type { SeedTrace } from '../tape.ts'
import { loadModule, modulePath } from '../wasm.ts'

const module = loadModule(modulePath())

/** The world's tables with one handler made anew from the world's own: what a plant changes. */
const planted = (name: string, change: (was: Handler) => Handler): Tables => (resource) => {
  const t = worldTables(resource)
  if (t === null) return null
  return { ...t, [name]: change(t[name] as Handler) }
}

/** A call's red text, held to its method and item. */
const named = (method: string, item: string): RegExp =>
  new RegExp(`^server \\d life \\d+ call \\d+ on link \\d+ \\(${method} on totals(\\.p\\d)?\\): differs at input \\d+ \\(event \\d+\\): ${item}$`)

for (const threads of ['group', 'shared2'] as const) test(`a methods seed's every call replays the same; a changed handler is named by the item it changes, under ${threads}`, async () => {
  const r = new Runner(module, readArgs(['--threads', threads], {}))
  try {
    await r.load()
    const before = { ...r.calls.counts }
    await r.seed('methods', 7)
    const trace = r.tapes.trace as SeedTrace
    const c = r.calls.counts
    assert.equal(c.seeds - before.seeds, 1, 'the runner replayed the seed\'s calls')
    const calls = c.calls - before.calls
    const held = { ends: c.ends - before.ends, asks: c.asks - before.asks, questions: c.questions - before.questions }
    assert.ok(calls > 10 && held.ends > 3 && held.asks > 10 && held.questions > 10, `${calls} calls: ${JSON.stringify(held)}`)
    // From the trace again, with the world's tables: the same calls, all the same.
    const again = await replayCalls(r.callFeed(worldTables), trace)
    assert.deepEqual({ red: again.red, calls: again.calls.length, ...heldOf(again.calls) }, { red: null, calls, ...held })
    // RP11's row: a counter at module level moves the value `stamp` writes.
    let n = 0
    const stamp = await replayCalls(r.callFeed(planted('stamp', (was) => (v, ctx) => was(((v as number) + ++n) % 1000, ctx))), trace)
    assert.match(stamp.red ?? '', named('stamp', 'question 1: its write 1'))
    // A handler that throws another text: the run's end.
    const boom = await replayCalls(r.callFeed(planted('boom', (was) => async (v, ctx) => {
      try {
        return await was(v, ctx)
      } catch {
        throw new Error('bang')
      }
    })), trace)
    assert.match(boom.red ?? '', named('boom', 'question 2: its end'))
    // One that gives what it read in place of reading again: the look its run asked is an end.
    const add = await replayCalls(r.callFeed(planted('add', () => async (v, ctx) => {
      const at = ctx.at as unknown as At
      const was = await at.get() ?? 0
      const now = 2000 + ((was as number) + (v as number)) % 1000
      at.set(now).then(() => {}, () => {})
      return { at: String(at), was, now, time: ctx.now(), id: ctx.id() }
    })), trace)
    assert.match(add.red ?? '', named('add', 'question 2: its end'))
    // A write to the other partition, an own ask, with another value: that ask's item.
    const spread = await replayCalls(r.callFeed(planted('spread', (was) => (v, ctx) => was((v as number) + 1, ctx))), trace)
    assert.match(spread.red ?? '', named('spread', 'own ask 1 copy 0: its item'))
    // What the main thread gave the run (METHODS pick 13): a time its run never asked, a read its
    // run never made, an id that is not the one it was given.
    const look = (change: (was: Handler, v: unknown, ctx: Ctx) => unknown): Promise<CallsResult> =>
      replayCalls(r.callFeed(planted('look', (was) => (v, ctx) => change(was, v, ctx))), trace)
    const [time, read, id] = [
      await look((was, v, ctx) => { ctx.now(); return was(v, ctx) }),
      await look(async (was, v, ctx) => { const out = await was(v, ctx); await (ctx.data as Record<string, At>).p9?.get({ version: true }); return out }),
      await look(async (was, v, ctx) => ({ ...await was(v, ctx) as object, id: 'one of its own' })),
    ]
    assert.match(time.red ?? '', named('look', "it asks the time, where its run's next note is \\w+"))
    assert.match(read.red ?? '', named('look', 'a read of its rows its run did not make there'))
    assert.match(id.red ?? '', named('look', 'its end'))
    // A plant leaves every other call the same: each counts the seed's calls.
    for (const p of [stamp, boom, add, spread, time, read, id]) assert.equal(p.calls.length, calls)
  } finally {
    r.close()
  }
})

test('a step that takes nothing is a step of its own: a hand-in at a later tick', async () => {
  // On this seed a step of server 1's first life hands nothing in; at a later tick its client is
  // due, and that step's hand-in has no take before it. A call right after makes its client as the
  // life's stood in that step. Read as one step with the take's, its own ask's time left is short.
  const r = new Runner(module, readArgs(['--threads', 'group'], {}))
  try {
    await r.load()
    await r.seed('methods', 15)
    assert.equal(r.calls.counts.seeds, 1, 'the runner replayed the seed\'s calls')
  } finally {
    r.close()
  }
})

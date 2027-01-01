// H5 (spec/METHODS.md picks 12 and 13, "The tests"; J12): what the main thread gives a run by
// itself, its clock, its ids, its own stream and how its reads that waited went, and that each is
// written down once, in the run's order and with the run's name, in the step's one hand-in.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import type { Ctx } from '../../client/src/types.ts'
import { type Note } from '../../debug/entries.ts'
import { aroundMain, outcome, settle } from './stub.ts'
import { P0, P1, call, finish, open, step, withMain } from './runs.ts'
import { at, said, withRig } from './waits.ts'
import { TIMEOUT } from '../../client/src/codec/code.ts'
import { idText } from '../../client/src/id.ts'
import { type Client } from '../../client/src/client.ts'
import { fero } from '../index.ts'

/** A note, short: its call's ask number, its kind and its value. */
const short = (n: Note): unknown[] => [n.ask, n.kind, ...(n.kind === 'time' ? [n.ms] : n.kind === 'id' ? [idText(n.id)] : n.kind === 'stream' ? [n.stream] : n.kind === 'waits' ? [n.read] : [n.read, n.code])]

test('H5: ctx.now() is the clock at its first ask and the same until the handler next waits; each time given is noted once', async () => {
  const got: number[] = []
  await withRig(async (ctx) => {
    got.push(ctx.now(), ctx.now())
    await null
    got.push(ctx.now())
    await at(ctx, P0).set(1)
    got.push(ctx.now(), ctx.now())
  }, async (x) => {
    const tick = x.now
    // The clock moves at each look, so a second read of it would show.
    Object.defineProperty(x, 'now', { get: () => { clock++; return clock }, configurable: true })
    let clock = tick
    const [w] = await x.start()
    await x.done(w, 1)
    x.step()
    assert.equal(got[0], got[1], 'the same in one turn')
    assert.equal(got[3], got[4])
    assert.ok((got[2] as number) > (got[0] as number) && (got[3] as number) > (got[2] as number), 'another after each wait')
    assert.deepEqual(x.line.notes().filter((n) => n.kind === 'time').map(short), [got[0], got[2], got[3]].map((ms) => [1, 'time', ms]))
  })
})

test('H5: ctx.id() is a new id at each call, in the order of its milliseconds, and noted with its run; two runs\' notes ride the step\'s one hand-in', async () => {
  const got: Record<string, string[]> = { a: [], b: [] }
  let now = 1_700_000_000_000
  await aroundMain({ now: () => now }, async (line, m) => {
    const make = (who: string) => (_v: unknown, ctx: Ctx): void => {
      for (let k = 0; k < 3; k++) { (got[who] as string[]).push(ctx.id()); now++ }
    }
    await open(line, m, { a: make('a'), b: make('b') })
    await call(line, m, 1, 'a', null)
    await call(line, m, 2, 'b', null)
    assert.deepEqual(line.notes(), [], 'no note goes before the step\'s end')
    finish(line, m)
    const ids = [...got['a'] as string[], ...got['b'] as string[]]
    assert.equal(new Set(ids).size, 6)
    for (const id of ids) assert.match(id, /^[0-7][0-9A-HJKMNP-TV-Z]{25}$/)
    assert.deepEqual([...ids].sort(), ids)
    assert.deepEqual(line.notes().map(short), [...(got['a'] as string[]).map((id) => [1, 'id', id]), ...(got['b'] as string[]).map((id) => [2, 'id', id])])
    assert.equal(line.calls.filter((c) => c.call === 'handIn').length, 1)
  })
})

test('H5: a run\'s stream is noted as it is made, before its own ask rides it; one id a run; it is let go once the run has ended', async () => {
  await withMain(async (line, m) => {
    await open(line, m, { go: (_v: unknown, ctx: Ctx) => { void at(ctx, P1).set(1); void at(ctx, P1).set(2) } })
    await call(line, m, 1, 'go', null)
    const { own } = step(line, m)
    const streams = line.notes().filter((n) => n.kind === 'stream')
    assert.equal(streams.length, 1)
    const c = m.client() as Client
    const held = c.streamIds
    assert.ok(own.length > 0)
    m.end()
    c.drain()
    assert.equal(c.streamIds, held - 1, 'its id is let go')
  })
})

test('H5: a read that waited is noted as it begins to wait and as it ends, by which of the run\'s reads it is; one answered at once writes nothing', async () => {
  const got: unknown[] = []
  await withRig(async (ctx) => {
    got.push(await at(ctx, P0).get())
    got.push(await at(ctx, P0).get({ when: (v: unknown) => v === 2 }))
    got.push(await said(at(ctx, P0).get({ when: () => false, timeout: 500 })))
    await at(ctx, P0).set(3)
  }, async (x) => {
    x.rows.put(P0, 1)
    await x.start()
    await x.rowsCome([P0, 2])
    await x.pass(1_000)
    x.step()
    assert.deepEqual(got, [1, 2, 'aborted refused'])
    assert.deepEqual(x.line.notes().filter((n) => n.kind !== 'stream').map(short), [[1, 'waits', 2], [1, 'ended', 2, 0], [1, 'waits', 3], [1, 'ended', 3, TIMEOUT]])
    const ends = x.line.notes().flatMap((n) => (n.kind === 'ended' ? [n.trips] : []))
    const trips = x.line.calls.filter((c) => c.call === 'take' || c.call === 'handIn').length
    assert.ok((ends[0] as number) <= (ends[1] as number) && (ends[1] as number) < trips, 'each names a take or a hand-in that was')
  })
})

test('H5: notes go down at the end of the step they were made in, alone where nothing else does, and a step with none makes no hand-in', async () => {
  let ids = 0
  await withRig(async (ctx) => {
    for (;;) {
      ctx.id()
      ids++
      await at(ctx, P0).get({ when: (v: unknown) => v === ids })
    }
  }, async (x) => {
    const handIns = (): number => x.line.calls.filter((c) => c.call === 'handIn').length
    await x.start()
    x.step()
    assert.deepEqual([handIns(), x.line.notes().map(short).map(([, kind]) => kind)], [1, ['id', 'waits']])
    x.step()
    assert.equal(handIns(), 1, 'none for a step with no note')
    await x.rowsCome([P0, 1])
    x.step()
    assert.equal(ids, 2)
    assert.deepEqual([handIns(), x.line.notes().map(short).map(([, kind]) => kind)], [2, ['id', 'waits', 'ended', 'id', 'waits']])
  })
})

test('H5: fero.now() and fero.id() are the world\'s, and write no note; ctx.now() is the world\'s too', async () => {
  await aroundMain({ now: () => 5_000 }, async (line, m) => {
    await open(line, m, { go: () => [fero.now(), fero.id()], given: (_: unknown, ctx: Ctx) => ctx.now() })
    await call(line, m, 1, 'go', null)
    await settle()
    const [h] = finish(line, m)
    assert.ok(h !== undefined && h.outcome.kind === 'ended')
    const [now, id] = h.outcome.value as [number, string]
    assert.equal(now, 5_000)
    assert.match(id, /^0000000/)
    assert.deepEqual(line.notes(), [])
    await call(line, m, 2, 'given', null)
    await settle()
    const [g] = finish(line, m)
    assert.deepEqual(g?.outcome, { kind: 'ended', value: 5_000 })
  })
  assert.equal(await outcome(Promise.resolve(fero.id().length)), 26)
})

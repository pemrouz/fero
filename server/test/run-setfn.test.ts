// H3's `set(fn)` and H4 (spec/METHODS.md, "The tests"; server/DESIGN.md 2.9): the client's own
// `set(fn)` (client/test/setfn.test.ts, F1 to F7) in a root call's handler, over this server's copy
// and by asks of the run's own; and `ctx.signal`. A step's is step.test.ts's.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import type { Ctx } from '../../client/src/types.ts'
import type { Own } from './entries.ts'
import { settle } from './stub.ts'
import { P0, P1, brief, code } from './runs.ts'
import { at, said, withRig } from './waits.ts'
import { FeroError } from '../../client/src/error.ts'

type Fn = (now: never) => unknown
type Any = Record<string, unknown>

/** A write asked, short: its row, its path, its value and its guard. */
const wrote = (w: { change: { rows: readonly unknown[], path: readonly unknown[], value: unknown }, guard: unknown }): unknown[] => [[...w.change.rows, ...w.change.path].join('.'), w.change.value, w.guard]
const asked = (o: Own | undefined): unknown[] => (o?.ask.item?.kind === 'write' ? wrote(o.ask.item.write as never) : [])
const v = (seq: number): unknown => ({ kind: 'version', version: { epoch: 0, seq } })

test('H3: set(fn) in a root call is an own ask guarded by the version read; after a conflict its next read is at the refusal\'s current, so it waits for the copy to get there (positions.2); its Ack is the write\'s', async () => {
  const seen: unknown[] = []
  let got: unknown
  await withRig(async (ctx) => {
    got = await at(ctx, P1).set(((now: number) => { seen.push(now); return now + 1 }) as Fn)
  }, async (x) => {
    x.rows.put(P1, 1)
    const [a] = await x.start()
    assert.deepEqual(asked(a), [P1, 2, v(1)])
    await x.lost(a, 2)
    assert.deepEqual([seen, x.step().own.length], [[1], 0], 'the copy still has what it read: no second try on it')
    await x.rowsCome([P1, 10]) // seq 2
    assert.deepEqual(seen, [1, 10])
    const [b] = x.step().own
    assert.deepEqual(asked(b), [P1, 11, v(2)])
    await x.done(b, 3)
    assert.deepEqual((got as { key: unknown }).key, [P1])
  })
})

test('H3: set(fn) with no row there is guarded by its absence, a field by its own value; fn giving undefined writes nothing', async () => {
  const got: unknown[] = []
  await withRig(async (ctx) => {
    const none = at(ctx, P0).set(((now: unknown) => { got.push(now); return { n: 1 } }) as Fn)
    const field = at(ctx, P0, 'n').set(((now: unknown) => { got.push(now); return 2 }) as Fn)
    got.push(await at(ctx, P0).set((() => undefined) as Fn))
    await Promise.all([none, field])
  }, async (x) => {
    const own = await x.start()
    assert.deepEqual(got, [undefined, undefined, undefined])
    assert.deepEqual(own.map(asked), [[P0, { n: 1 }, { kind: 'absent' }], [`${P0}.n`, 2, { kind: 'absent' }]])
  })
  await withRig((ctx) => at(ctx, P0, 'n').set(((now: number) => now + 1) as Fn), async (x) => {
    x.rows.put(P0, { n: 3 })
    assert.deepEqual((await x.start()).map(asked), [[`${P0}.n`, 4, { kind: 'equals', value: 3 }]])
  })
})

test('H3: a set(fn) the handler never awaited lands: the run\'s end waits for it, through its conflicts too, and one that writes nothing holds it no longer', async () => {
  await withRig((ctx) => {
    void at(ctx, P0).set(((now: number) => now + 1) as Fn)
    ;(ctx.data as Any)[P1] = ((now: number) => now + 1) as Fn
    return 'said'
  }, async (x) => {
    x.rows.put(P0, 1) // seq 1
    x.rows.put(P1, 1) // seq 2
    const own = await x.start()
    const a = own.find((o) => asked(o)[0] === P0), b = own.find((o) => asked(o)[0] === P1)
    await x.lost(a, 3)
    await x.rowsCome([P0, 7]) // seq 3
    const next = x.step()
    assert.deepEqual([next.ends, next.own.map(asked)], [[], [[P0, 8, v(3)]]])
    await x.done(next.own[0], 4)
    assert.deepEqual(x.step().ends, [], 'the other row\'s is still out')
    await x.done(b, 5)
    assert.deepEqual(x.step().ends.map(brief), [['ended', 'said']])
  })
  await withRig((ctx) => { void at(ctx, P0).set(((now: number) => (now === 1 ? 2 : undefined)) as Fn) }, async (x) => {
    x.rows.put(P0, 1)
    const [a] = await x.start()
    await x.lost(a, 2)
    await x.rowsCome([P0, 7]) // seq 2
    const { ends, own } = x.step()
    assert.deepEqual([ends.map(brief), own], [[['ended', undefined]], []])
  })
  // Its read waits for the copy past the handler's end, which ends the handler's own waits.
  await withRig(async (ctx) => {
    await at(ctx, P1).set(5)
    void at(ctx, P1).set(((now: number) => now + 1) as Fn)
  }, async (x) => {
    x.rows.put(P1, 1)
    const [a] = await x.start()
    await x.done(a, 2)
    assert.deepEqual([x.step().ends, x.points], [[], 1])
    await x.rowsCome([P1, 5]) // seq 2
    const [b] = x.step().own
    assert.deepEqual(asked(b), [P1, 6, v(2)])
    await x.done(b, 3)
    assert.deepEqual(x.step().ends.map(brief), [['ended', undefined]])
  })
})

test('H3: what set(fn) refuses, and a throw from fn, in a handler as on a client; after the run\'s end it is refused; a close of its resource ends one that waits', async () => {
  const got: unknown[] = []
  let late: Ctx | null = null
  await withRig(async (ctx) => {
    late = ctx
    const l = at(ctx, P0) as unknown as { set(v: unknown, o?: unknown): PromiseLike<unknown> }
    for (const [fn, o] of [[() => { throw new Error('boom') }], [() => () => 1], [() => 1, { if: { present: true } }], [() => 1, { ttl: '1s' }], [async () => 1]] as [unknown, unknown?][]) got.push(await said(l.set(fn, o)))
    try { (ctx.data as Any)[''] = () => 1 } catch (e) { got.push(code(e)) }
  }, async (x) => {
    await x.start()
    assert.deepEqual(got, ['error: boom', 'bad-arg refused', 'bad-arg refused', 'bad-arg refused', 'unencodable refused', 'invalid-key refused'])
    assert.equal(await said((at(late as unknown as Ctx, P0) as unknown as { set(v: unknown): PromiseLike<unknown> }).set(() => 1)), 'unknown refused')
  })
  got.length = 0
  await withRig(async (ctx) => {
    await at(ctx, P1).set(5)
    got.push(await said(at(ctx, P1).set((() => 1) as Fn)))
  }, async (x) => {
    const [a] = await x.start()
    await x.done(a, 9)
    x.m.close('orders')
    await settle()
    assert.deepEqual(got, ['closed refused'])
  })
})

test('H4: ctx.signal aborts once, when the handler has settled, by a value or a throw, and not before; its reason is a FeroError aborted; one signal however often it is read (methods.3)', async () => {
  for (const end of ['value', 'throw', 'at once'] as const) {
    const log: unknown[] = []
    let go = (): void => {}
    let signal: AbortSignal | null = null
    await withRig((ctx) => {
      signal = ctx.signal
      assert.equal(ctx.signal, signal)
      signal.addEventListener('abort', () => { log.push('abort') })
      if (end === 'at once') { log.push('ends'); return 1 }
      return (async () => {
        await new Promise<void>((ok) => { go = ok })
        log.push('ends')
        if (end === 'throw') throw new Error('no')
      })()
    }, async (x) => {
      await x.start()
      assert.deepEqual(log, end === 'at once' ? ['ends', 'abort'] : [], end)
      go()
      await settle()
      assert.deepEqual(log, ['ends', 'abort'], end)
      const why = (signal as unknown as AbortSignal).reason as unknown
      assert.ok(why instanceof FeroError && why.code === 'aborted')
      x.step()
      assert.deepEqual(log, ['ends', 'abort'])
    })
  }
})

test('H4: ctx.signal is made at its first read: a handler that never asks makes none', async () => {
  const real = globalThis.AbortController
  let made = 0
  globalThis.AbortController = class extends real { constructor() { super(); made++ } }
  try {
    for (const reads of [false, true]) {
      made = 0
      await withRig(async (ctx) => {
        await at(ctx, P0).get()
        if (reads) for (let i = 0; i < 3; i++) void ctx.signal
      }, async (x) => { await x.start() })
      assert.equal(made, reads ? 1 : 0)
    }
  } finally {
    globalThis.AbortController = real
  }
})

test('H4: ctx.signal aborts at a close of the run\'s resource; first read after the end, it has aborted; a get() takes it', async () => {
  let signal: AbortSignal | null = null
  let kept: Ctx | null = null
  const got: unknown[] = []
  await withRig(async (ctx) => {
    signal = ctx.signal
    kept = ctx
    got.push(await said(at(ctx, P0).get({ when: () => false, signal: ctx.signal })))
  }, async (x) => {
    await x.start()
    assert.equal((signal as unknown as AbortSignal).aborted, false)
    x.m.close('orders')
    await settle()
    assert.deepEqual([(signal as unknown as AbortSignal).aborted, got], [true, ['closed refused']])
    assert.equal((kept as unknown as Ctx).signal, signal)
  })
  let late: Ctx | null = null
  await withRig((ctx) => { late = ctx }, async (x) => {
    await x.start()
    assert.equal((late as unknown as Ctx).signal.aborted, true)
  })
})

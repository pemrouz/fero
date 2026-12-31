// H2 and H3 (spec/METHODS.md, "The tests"; server/DESIGN.md 2.9): a handler's `get()` that waits, on
// a scripted line whose call 6 a small row store answers and whose fresh points the test ends
// (waits.ts). Never behind what the handler was told: its own write to a row, a nested
// call's end, the root. Then `{ fresh: true }`, `{ when }`, and each end of a wait.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import type { Ctx } from '../../client/src/types.ts'
import { aroundMain, settle } from './stub.ts'
import { OUT, Rows } from './rowstore.ts'
import { P0, P1, brief, call, finish, open, step } from './runs.ts'
import { at, root, said, withRig } from './waits.ts'
import { slotOfText } from '../../client/src/codec/slot.ts'

/** A row of `P1`'s slot, and not `P1`. */
const BESIDE = ((): string => { for (let k = 0; ; k++) if (`q${k}` !== P1 && slotOfText(`q${k}`) === slotOfText(P1)) return `q${k}` })()
/** A row of `P1`'s group in another slot. */
const APART = ((): string => { for (let k = 0; ; k++) if (slotOfText(`r${k}`) >= 2048 && slotOfText(`r${k}`) !== slotOfText(P1)) return `r${k}` })()

test('H2: after its write to a row, a handler\'s get() waits for the copy, and gives the write once its record is here, before the point asked meanwhile ends', async () => {
  const got: unknown[] = []
  await withRig(async (ctx) => {
    await at(ctx, P1).set({ n: 2 })
    got.push('told')
    got.push(await at(ctx, P1, 'n').get())
    got.push(await at(ctx, P1).get({ version: true }))
  }, async (x) => {
    x.rows.put(P1, { n: 1 }) // seq 1
    const [w] = await x.start()
    await x.done(w, 3)
    assert.deepEqual(got, ['told'], 'the copy holds the row of before, so the read waits')
    assert.equal(x.points, 1)
    await x.rowsCome([P0, 0]) // seq 2
    assert.deepEqual([got.length, x.reads], [1, 1], 'a take of the other group is no reason to look')
    await x.rowsCome([P1, { n: 2 }]) // seq 3
    assert.deepEqual([got[1], (got[2] as unknown as { value: unknown }).value], [2, { n: 2 }])
    assert.equal(x.points, 1, 'a slot known to be held asks no point')
    await x.point(1)
    assert.deepEqual(finish(x.line, x.m).map(brief), [['ended', undefined]])
  })
})

test('H2: a row at the place already asks no point, and nothing waits; its slot is then known held, so another row of it asks none', async () => {
  let got: unknown
  await withRig(async (ctx) => {
    await at(ctx, P1).set(5)
    got = [await at(ctx, P1).get(), await at(ctx, BESIDE).get()]
  }, async (x) => {
    x.rows.put(P1, 5)
    const [w] = await x.start()
    await x.done(w, 1)
    assert.deepEqual([got, x.points, x.reads], [[5, undefined], 0, 2])
  })
})

test('H2: where no record can say it, the point does: a row removed, another row of its slot, the root; one point a turn, and none once the slot is known held', async () => {
  for (const what of ['removed', 'beside', 'root'] as const) {
    const got: unknown[] = []
    await withRig(async (ctx) => {
      if (what === 'removed') await at(ctx, P1).remove()
      else await at(ctx, P1).set(9)
      const l = what === 'removed' ? at(ctx, P1) : what === 'beside' ? at(ctx, BESIDE) : root(ctx)
      got.push(...await Promise.all([l.get(), l.get()]))
      got.push(await l.get())
    }, async (x) => {
      x.rows.put(P1, 1)
      x.rows.put(BESIDE, 'b')
      const [w] = await x.start()
      await x.done(w, 3)
      assert.deepEqual([got, x.points], [[], 1], what)
      await x.rowsCome([P1, what === 'removed' ? OUT : 9]) // seq 3
      assert.equal(got.length, 0, `${what}: the record is here, and nothing the read sees says so`)
      await x.point(1)
      const want = what === 'removed' ? undefined : what === 'beside' ? 'b' : { [P1]: 9, [BESIDE]: 'b' }
      assert.deepEqual([got, x.points], [[want, want, want], 1], what)
    })
  }
})

test('H2: after a nested call that wrote more than it names, the next read waits for a point, once, whatever its group', async () => {
  const got: unknown[] = []
  await withRig(async (ctx) => {
    await (at(ctx, P1) as unknown as { other(): PromiseLike<unknown> }).other()
    got.push(await at(ctx, P0).get())
    got.push(await at(ctx, APART).get(), await at(ctx, P1).get())
  }, async (x) => {
    x.rows.put(P0, 'mine')
    x.rows.put(P1, 1)
    x.rows.put(APART, 'a')
    const [c] = await x.start()
    await x.done(c, 0, [])
    assert.deepEqual([got, x.points], [[], 1], 'the first waits')
    await x.rowsCome([P0, 'mine 2'])
    assert.equal(got.length, 0)
    await x.point(1)
    assert.deepEqual([got, x.points], [['mine 2', 'a', 1], 1])
  })
})

test('P3 after a nested call that names where it wrote, a read waits for those places alone: a row there already asks no point, one behind waits for its row or a point, and a slot not named waits for nothing (spec/METHODS.md pick 20)', async () => {
  const got: unknown[] = []
  const nested = (ctx: Ctx): PromiseLike<unknown> => (at(ctx, P1) as unknown as { other(): PromiseLike<unknown> }).other()
  await withRig(async (ctx) => {
    await nested(ctx)
    got.push(await at(ctx, P0).get(), await at(ctx, P1).get())
    await nested(ctx)
    got.push(await at(ctx, P0).get())
    got.push(await at(ctx, P1).get())
  }, async (x) => {
    x.rows.put(P0, 'mine')
    x.rows.put(P1, 1)
    const wrote = (seq: number) => [{ slot: slotOfText(P1), at: { epoch: 0, seq } }]
    const [first] = await x.start()
    await x.done(first, 0, wrote(2))
    assert.deepEqual([got, x.points], [['mine', 1], 0], 'the copy holds what it wrote')
    const [second] = x.step().own
    await x.done(second, 0, wrote(3))
    assert.deepEqual([got, x.points], [['mine', 1, 'mine'], 1], 'the row it wrote is behind')
    await x.rowsCome([P1, 2])
    assert.deepEqual([got, x.points], [['mine', 1, 'mine', 2], 1])
  })
})

test('H2: a point asked before the answer is no proof: a read made after a later answer asks its own', async () => {
  const got: unknown[] = []
  await withRig(async (ctx) => {
    await at(ctx, P1).remove()
    const first = at(ctx, P1).get().then((v) => got.push(['first', v]))
    await at(ctx, P1).set(7)
    const then = at(ctx, P1).get().then((v) => got.push(['then', v]))
    await Promise.all([first, then])
  }, async (x) => {
    x.rows.put(P1, 1)
    const [a] = await x.start()
    await x.done(a, 2)
    assert.equal(x.points, 1)
    const [b] = step(x.line, x.m).own
    await x.done(b, 3)
    assert.equal(x.points, 2)
    await x.rowsCome([P1, OUT]) // seq 2
    await x.point(1)
    assert.deepEqual(got, [['first', undefined]])
    await x.rowsCome([P1, 7]) // seq 3
    assert.deepEqual(got[1], ['then', 7])
  })
})

test('H2: a point not reached is asked again 200 ms later, while a read waits for it, and the main thread asks for that step', async () => {
  const got: unknown[] = []
  await withRig(async (ctx) => {
    got.push(await at(ctx, P0).get({ fresh: true }))
  }, async (x) => {
    x.rows.put(P0, 1)
    await x.start()
    await x.point(1, false)
    assert.deepEqual([x.points, x.m.due()], [1, x.now + 200])
    await x.pass(199)
    assert.equal(x.points, 1)
    await x.pass(1)
    assert.equal(x.points, 2)
    await x.rowsCome([P0, 2])
    assert.deepEqual(got, [], 'fresh waits for its point, whatever comes')
    await x.point(2)
    assert.deepEqual([got, x.m.due()], [[2], null])
  })
})

test('H2: a point not reached leaves no time to wake at once the reads that asked it have ended', async () => {
  let end = (): void => {}
  await withRig(async (ctx) => {
    void at(ctx, P0).get({ fresh: true }).catch(() => {})
    void at(ctx, P1).get({ fresh: true }).catch(() => {})
    await new Promise<void>((ok) => { end = ok })
  }, async (x) => {
    await x.start()
    await x.point(1, false)
    assert.deepEqual([x.points, x.m.due()], [1, x.now + 200])
    end()
    await x.pass(1)
    assert.deepEqual([x.points, x.m.due()], [1, null])
  })
})

test('H3: get({ when }) is tested on each new version of its row alone: here, after a take, once the row comes, goes and comes back; the value it passed is the answer', async () => {
  const seen: unknown[] = []
  let got: unknown
  await withRig(async (ctx) => {
    got = await at(ctx, P1, 'n').get({ when: (v: unknown) => { seen.push(v); return v === 3 } })
  }, async (x) => {
    x.rows.put(P1, { n: 1 })
    await x.start()
    await x.rowsCome([APART, 1])
    await x.rowsCome([P0, 1])
    await x.rowsCome([P1, { n: 2 }])
    await x.rowsCome([P1, OUT])
    await x.rowsCome([APART, 2])
    await x.rowsCome([P1, { n: 3 }])
    assert.deepEqual([seen, got], [[1, 2, undefined, 3], 3])
    const before = x.reads
    await x.rowsCome([P1, { n: 4 }])
    assert.deepEqual([x.reads, x.points], [before, 0], 'nothing reads after, and no point was asked')
  })
})

test('H3: a when that passes at once waits for nothing; one that throws rejects with what it threw, at once and later; on the root it is given every row', async () => {
  const got: unknown[] = []
  await withRig(async (ctx) => {
    got.push(await at(ctx, P0).get({ when: (v: unknown) => v === 1 }))
    got.push(await said(at(ctx, P0).get({ when: () => { throw new Error('no') } })))
    got.push(await said(at(ctx, P0).get({ when: (v: unknown) => { if (v === 2) throw new Error('two'); return false } })))
    got.push(await root(ctx).get({ when: (v: unknown) => Object.keys(v as object).length === 2 }))
  }, async (x) => {
    x.rows.put(P0, 1)
    await x.start()
    assert.deepEqual(got, [1, 'error: no'])
    await x.rowsCome([P0, 2])
    assert.deepEqual(got.slice(2), ['error: two'])
    await x.rowsCome([P1, 3])
    assert.deepEqual(got.slice(3), [{ [P0]: 2, [P1]: 3 }])
  })
})

test('H3: each end of a wait: its timeout, its signal, the resource\'s close; the wait then holds no timer', async () => {
  const got: unknown[] = []
  const stop = new AbortController()
  let handle: { close(): unknown } | null = null
  await aroundMain({ now: () => clock.now }, async (line, m) => {
    const rows = new Rows()
    line.answer = (_res, q) => rows.answer(q)
    rows.put(P0, 1)
    handle = await open(line, m, { go: async (_v: unknown, ctx: Ctx) => {
      const never = (): boolean => false
      got.push(await said(at(ctx, P0).get({ when: never, timeout: 50 })))
      got.push(await said(at(ctx, P0).get({ fresh: true, timeout: '1s', signal: stop.signal })))
      got.push(await said(at(ctx, P0).get({ when: never })))
    } }) as unknown as { close(): unknown }
    await call(line, m, 1, 'go', null)
    assert.equal(m.due(), clock.now + 50)
    clock.now += 50
    m.begin()
    await settle()
    assert.deepEqual([got, m.due()], [['aborted refused'], clock.now + 1000])
    stop.abort()
    await settle()
    assert.deepEqual([got.length, m.due()], [2, null])
    void handle.close()
    await settle()
    assert.deepEqual(got, ['aborted refused', 'aborted refused', 'closed refused'])
  })
})
const clock = { now: 5_000 }

test('H3: the run\'s end ends its waits aborted, awaited or not, and one no one awaits is no unhandled rejection', async () => {
  const loose: unknown[] = []
  const hear = (e: unknown): void => { loose.push(e) }
  process.on('unhandledRejection', hear)
  try {
    const got: unknown[] = []
    let kept: Ctx | null = null
    await withRig((ctx) => {
      kept = ctx
      void at(ctx, P0).get({ when: () => false })
      void said(at(ctx, P0).get({ when: () => false })).then((v) => got.push(v))
      return 'gone'
    }, async (x) => {
      await x.start()
      await settle()
      assert.deepEqual(got, ['aborted refused'])
      const before = x.reads
      await x.rowsCome([P0, 1])
      assert.equal(x.reads, before, 'nothing looks for them any more')
      assert.equal(await said(at(kept as unknown as Ctx, P0).get({ when: () => false })), 'aborted refused', 'and none starts after the end')
    })
    await new Promise((ok) => { setTimeout(ok, 10) })
    assert.deepEqual(loose, [])
  } finally {
    process.off('unhandledRejection', hear)
  }
})

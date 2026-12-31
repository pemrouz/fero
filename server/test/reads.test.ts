// H1 (spec/METHODS.md, "The tests"; server/DESIGN.md 2.9): a root call's `get()` on a scripted line
// whose call 6 a small row store answers (rowstore.ts). Each form of it against a model of the
// rows, seeded, on both groups' rows: a row, a field, the row's version, every row; as of the last
// take; the value frozen, and made anew each time. A read is one call 6, one pass for the root,
// and nothing after; no own ask, no subscription. What is refused, and with what.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import type { Main } from '../main.ts'
import type { Ctx } from '../../client/src/types.ts'
import type { ReadQuery } from '../line.ts'
import { settle, take, type Script } from './stub.ts'
import { OUT, Rows } from './rowstore.ts'
import { P0, P1, brief, call, code, drive, finish, open, withMain } from './runs.ts'
import { versionText } from '../../client/src/codec/version.ts'
import { slotOfText } from '../../client/src/codec/slot.ts'

interface Lens { get(o?: unknown): Promise<unknown>, set(v: unknown): PromiseLike<unknown>, [k: string]: unknown }

/** A main thread whose line answers call 6 from a row store, its method `go` the function given, called on the root. */
const withRows = (go: (ctx: Ctx, arg: unknown) => unknown, fn: (x: { line: Script, m: Main, rows: Rows, reads: () => ReadQuery[] }) => Promise<void>): Promise<void> =>
  withMain(async (line, m) => {
    const rows = new Rows()
    line.answer = (_res, q) => rows.answer(q)
    await open(line, m, { go: (arg: unknown, ctx: Ctx) => go(ctx, arg) })
    await fn({ line, m, rows, reads: () => line.calls.flatMap((c) => (c.call === 'read' ? [c.q] : [])) })
  })

/** What a read came to: its value, or its error's code. */
const said = (p: Promise<unknown>): Promise<unknown> => p.then((v) => v, code)
/** The lens at `steps` from the root. */
const at = (ctx: Ctx, ...steps: string[]): Lens => {
  let l = ctx.data as unknown as Lens
  for (const s of steps) l = l[s] as Lens
  return l
}
const frozenDeep = (v: unknown): boolean =>
  v === null || typeof v !== 'object' || ArrayBuffer.isView(v) || (Object.isFrozen(v) && Object.values(v).every(frozenDeep))

test('a handler\'s get() gives the row as of the last take, frozen, by one call 6 and no ask; no row is undefined', async () => {
  const got: unknown[] = []
  await withRows(async (ctx) => {
    got.push(await at(ctx, P0).get())
    got.push(await at(ctx, P1, 'lines', '0', 'n').get(), await at(ctx, 'nobody').get(), await at(ctx, 'nobody', 'x').get())
    return 'read'
  }, async ({ line, m, rows, reads }) => {
    rows.put(P0, { n: 1, tags: ['a', { b: 2 }] })
    rows.put(P1, { lines: [{ n: 7 }] })
    await call(line, m, 1, 'go', null)
    assert.deepEqual(got, [{ n: 1, tags: ['a', { b: 2 }] }, 7, undefined, undefined])
    assert.ok(frozenDeep(got[0]), 'the value is frozen, and all in it')
    assert.deepEqual(reads().map((q) => q.form), ['key', 'key', 'key', 'key'], 'one call 6 a read')
    assert.deepEqual(finish(line, m).map(brief), [['ended', 'read']])
    assert.deepEqual([line.own(), line.names().filter((n) => n === 'sub' || n === 'listen' || n === 'fresh')], [[], []], 'no trip, no subscription, no point')
    const before = reads().length
    line.takes.push(rows.take([[P0, 5]], 'lean'))
    m.turn()
    await settle()
    m.finish()
    assert.equal(reads().length, before, 'nothing is read after')
  })
})

test('two reads of a row are two objects, and a read after a take gives the row that take left', async () => {
  const got: unknown[] = []
  await withRows(async (ctx) => {
    const l = at(ctx, P1)
    const [a, b] = [await l.get(), await l.get()]
    got.push(a === b, a)
    await at(ctx, P0).set(1)
    got.push(await l.get())
  }, async ({ line, m, rows }) => {
    rows.put(P1, { n: 1 })
    await call(line, m, 1, 'go', null)
    assert.deepEqual(got, [false, { n: 1 }])
    line.takes.push(rows.take([[P1, { n: 2 }]], 'lean'))
    m.turn()
    await drive(line, m)
    assert.deepEqual(got.slice(2), [{ n: 2 }])
  })
})

test('{ version: true } gives the row\'s version beside the value; the root gives every row, by one pass', async () => {
  const got: unknown[] = []
  await withRows(async (ctx) => {
    got.push(await at(ctx, P0).get({ version: true }), await at(ctx, P1, 'n').get({ version: true }), await at(ctx, 'nobody').get({ version: true }))
    got.push(await (ctx.data as unknown as Lens).get(), await said((ctx.data as unknown as Lens).get({ version: true })))
  }, async ({ line, m, rows, reads }) => {
    rows.put(P0, 'one') // seq 1
    rows.put(P1, { n: 2 }) // seq 2
    rows.put('__proto__x', 3)
    await call(line, m, 1, 'go', null)
    const every = { [P0]: 'one', [P1]: { n: 2 }, __proto__x: 3 }
    assert.deepEqual(got, [{ value: 'one', version: versionText(0, 1) }, { value: 2, version: versionText(0, 2) }, undefined, every, 'bad-arg refused'])
    assert.ok(frozenDeep(got[3]) && Object.isFrozen(got[0]))
    // Three rows, two a call (`perPass`): two calls of the pass, the second from the first's cursor.
    assert.deepEqual(reads().map((q) => q.form), ['key', 'key', 'key', 'pass', 'pass'])
  })
})

test('what a handler\'s get() refuses, each with no call 6: its options, its key, an aborted signal, fresh on the root, a name into an array', async () => {
  const got: unknown[] = []
  await withRows(async (ctx) => {
    const l = at(ctx, P0)
    const gone = new AbortController()
    gone.abort()
    got.push(await said(l.get({ versio: true })), await said(l.get(1)), await said(l.get({ version: 1 })), await said(l.get({ version: true, when: () => true })))
    got.push(await said(at(ctx, 'a', '').get()), await said(l.get({ signal: gone.signal })), await said((ctx.data as unknown as Lens).get({ fresh: true })))
  }, async ({ line, m, rows, reads }) => {
    rows.put(P0, { tags: ['a'] })
    await call(line, m, 1, 'go', null)
    assert.deepEqual(got, ['bad-arg refused', 'bad-arg refused', 'bad-arg refused', 'bad-arg refused', 'invalid-key refused', 'aborted refused', 'bad-arg refused'])
    assert.deepEqual(reads(), [])
  })
  const into: unknown[] = []
  await withRows(async (ctx) => {
    into.push(await said(at(ctx, P0, 'tags', 'length').get()), await said(at(ctx, P0, 'tags', '0').get()))
  }, async ({ line, m, rows }) => {
    rows.put(P0, { tags: ['a'] })
    await call(line, m, 1, 'go', null)
    assert.deepEqual(into, ['bad-path refused', 'a'], 'an array is stepped into by an index alone')
  })
})

test('a row past the room grows it, and its value is whole', async () => {
  const long = 'x'.repeat(300_000)
  let got: unknown
  await withRows(async (ctx) => { got = await at(ctx, P0, 't').get() }, async ({ line, m, rows, reads }) => {
    rows.put(P0, { t: long })
    await call(line, m, 1, 'go', null)
    assert.equal(got, long)
    // 64 KiB, 128, 256, then 512: asked again while 0 is the answer.
    assert.equal(reads().length, 4)
  })
})

test('a read after its run ended is answered while the resource is open, and closed after', async () => {
  let ctx: Ctx | null = null
  let handle: { close(): unknown } | null = null
  await withMain(async (line, m) => {
    const rows = new Rows()
    line.answer = (_res, q) => rows.answer(q)
    handle = await open(line, m, { go(_a: unknown, c: Ctx) { ctx = c } }) as unknown as { close(): unknown }
    rows.put(P0, 1)
    await call(line, m, 1, 'go', null)
    finish(line, m)
    assert.equal(await said(at(ctx!, P0).get()), 1)
    void handle.close()
    const before = line.calls.length
    assert.equal(await said(at(ctx!, P0).get()), 'closed refused')
    assert.deepEqual(line.calls.slice(before).filter((c) => c.call === 'read'), [], 'the closed resource is not read')
  })
})

/** A fixed draw (mulberry32), from 0 up to 1, so every run is the same. */
const drawer = (seed: number): (() => number) => {
  let a = seed
  return () => {
    a = (a + 0x6d2b79f5) | 0
    let t = Math.imul(a ^ (a >>> 15), 1 | a)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32
  }
}
/** A value drawn small, nested now and then. */
const draw = (r: () => number, deep = 0): unknown => {
  const k = Math.floor(r() * (deep > 2 ? 4 : 6))
  if (k === 0) return Math.floor(r() * 100)
  if (k === 1) return `t${Math.floor(r() * 9)}`
  if (k === 2) return r() < 0.5
  if (k === 3) return null
  if (k === 4) return Array.from({ length: Math.floor(r() * 3) }, () => draw(r, deep + 1))
  return Object.fromEntries(['a', 'b', 'c'].filter(() => r() < 0.6).map((f) => [f, draw(r, deep + 1)]))
}
/** The model's own walk: the value at `path`, or 'bad-path' where a name steps into an array. */
const walk = (v: unknown, path: readonly string[]): unknown => {
  for (const s of path) {
    if (Array.isArray(v)) {
      if (!/^\d+$/.test(s)) return 'bad-path refused'
      v = v[Number(s)]
    } else if (v !== null && typeof v === 'object') v = (v as Record<string, unknown>)[s]
    else return undefined
  }
  return v
}

test('seeded: every form of get() against a model of the rows, after each take, over both groups', async () => {
  let read = 0
  let into = 0
  for (let seed = 1; seed <= 40; seed++) {
    const r = drawer(seed)
    const keys = Array.from({ length: 6 }, (_, k) => `k${k}`)
    if (seed === 1) assert.deepEqual([...new Set(keys.map((k) => slotOfText(k) >= 2048))].length, 2, 'rows of both groups')
    const model = new Map<string, { value: unknown, seq: number }>()
    let seq = 0
    const bad: string[] = []
    let ask = 0
    await withRows(async (ctx) => {
      for (let n = 0; n < 6; n++) {
        const key = keys[Math.floor(r() * keys.length)] as string
        const path = ['a', 'b', '0', '1'].filter(() => r() < 0.3)
        const had = model.get(key)
        const want = walk(had?.value, path)
        const form = Math.floor(r() * 3)
        if (form === 0) {
          const got = await said((ctx.data as unknown as Lens).get())
          const all = Object.fromEntries([...model].map(([k, v]) => [k, v.value]))
          try { assert.deepEqual(got, all); assert.ok(frozenDeep(got)) } catch { bad.push(`seed ${seed}: every row: ${JSON.stringify(got)} for ${JSON.stringify(all)}`) }
        } else {
          const got = await said(at(ctx, key, ...path).get(form === 1 ? undefined : { version: true }))
          const expect = want === 'bad-path refused' || form === 1 ? want : had === undefined ? undefined : { value: want, version: versionText(0, had.seq) }
          try { assert.deepEqual(got, expect); assert.ok(frozenDeep(got)) } catch { bad.push(`seed ${seed}: ${[key, ...path].join('.')} form ${form}: ${JSON.stringify(got)} for ${JSON.stringify(expect)}`) }
          if (want === 'bad-path refused') into++
        }
        read++
      }
    }, async ({ line, m, rows }) => {
      for (let step = 0; step < 8; step++) {
        const changes = Array.from({ length: 1 + Math.floor(r() * 4) }, (): [string, unknown] => [keys[Math.floor(r() * keys.length)] as string, r() < 0.25 ? OUT : draw(r)])
        // The store numbers each change that lands; a remove of no row is none.
        for (const [k, v] of changes) {
          if (v === OUT) { if (model.delete(k)) seq++ } else model.set(k, { value: v, seq: ++seq })
        }
        const items = rows.items(changes, 'lean')
        if (items.length > 0) line.takes.push(take(...items))
        await call(line, m, ++ask, 'go', null)
        finish(line, m)
      }
    })
    assert.deepEqual(bad, [])
  }
  assert.ok(read === 40 * 8 * 6 && into > 20, `${read} reads, ${into} of a name into an array`)
})

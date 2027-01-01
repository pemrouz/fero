// The file of a saved call (debug/DESIGN.md 2.5, 5 bar 8): each thing a handler may do, and each thing
// it may be told, is in the file as the page says, and runs again the same from there.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import '../../server/test/solo.ts'
import { op } from '../../client/src/op.ts'
import type { Opened } from '../../client/src/index.ts'
import { fero } from '../../server/open.ts'
import { methodsOf } from '../../server/handler/methods.ts'
import { world } from '../../server/test-world/world.ts'
import { type LineCall, cut } from '../cut.ts'
import { type Act, callOf, fileIn, fileOf, textOf } from '../file.ts'
import { heard } from '../fork.ts'
import { alone } from '../host.ts'
import type { Code } from '../play.ts'
import { cutOf, runs, save, savedIn } from '../saved.ts'
import { stepsOf } from '../tries.ts'

type Any = any
const codeOf = (methods: object, check: unknown = null): Code => ({ check, methods: methodsOf('shop', methods) }) as Code

/** A file's method, what its call was given, and its steps, as it lays them out. */
const stepsIn = (text: string): string => {
  const { method, given } = JSON.parse(text) as Record<string, unknown>, from = text.indexOf('"steps": [\n')
  return [[method, ...(given === undefined ? [] : [JSON.stringify(given)])].join(' '), ...(from < 0 ? [] : [text.slice(from + 11, text.lastIndexOf('\n  ]')).replaceAll(/^ {4}/gm, '')])].join('\n')
}

/** The calls that `run` makes of `shop`, served with these `methods` and this `check` over `rows`: what each one's file has. Each runs again the same out of its file, and tells the same story. */
const kept = async (o: { rows?: 'grouped', check?: (next: Any) => unknown, methods: object }, rows: object, run: (data: Any) => Promise<unknown>): Promise<string> => {
  const line: LineCall[] = [], w = world({ shuffle: false, rows: { shop: rows as Record<string, unknown> } }, heard(line, () => w.now()))
  try {
    await fero('shop', { server: true, ...o } as Any)
    const made = run((await fero('shop', (o.rows === undefined ? {} : { rows: o.rows }) as Any) as Opened).data)
    let over = false
    const ended = (): void => { over = true }
    made.then(ended, ended)
    while (!over) await w.advance(10)
    await made
  } finally {
    await w.close()
  }
  const all: string[] = []
  for (const c of cut(line)) await alone(async (client): Promise<void> => {
    const { file, ...rest } = await save(c, codeOf(o.methods, o.check), { client, patience: 50 }), text = textOf(file)
    assert.deepEqual(rest, { same: true, differs: null }, c.method)
    assert.deepEqual(stepsOf(savedIn(text), null), stepsOf(c, null), c.method)
    all.push(stepsIn(text))
  })
  return all.join('\n\n')
}

/** What a refusal is told by, or null. */
const no = (p: PromiseLike<unknown>): PromiseLike<unknown> => p.then(() => null, (e: Any) => e.reason || e.code)

test('a method on a row: each step is what it asked in one go, each act with what came of it', async () => {
  const methods = {
    ops: { at: 'row', run: async (n: number, { at }: Any) => {
      const { value } = await at.left.set(op.incr(-n, { min: 0 }))
      void at.tags.set(op.push('new', 'old'))
      void at.set(op.merge({ by: 'ann' }))
      void at.note.remove()
      return value
    } },
    low: { at: 'row', run: async (_: unknown, { at }: Any) => { await at.left.set(op.incr(-9, { min: 0 })) } },
    over: { at: 'row', run: async (_: unknown, { at }: Any) => { await at.left.set(-1) } },
    guards: { at: 'row', run: async (_: unknown, { at }: Any) => {
      const { version, value } = await at.get({ version: true })
      void at.set({ ...value, seen: 1 }, { if: { version }, ttl: '1h' })
      const two = [no(at.left.set(7, { if: { equals: 8 } })), no(at.set({ left: 7 }, { if: 'absent' }))]
      return [...await Promise.all(two), await at.by.first.get(), await at.gone.get()]
    } },
    many: { at: 'row', run: async (_: unknown, { at, batch }: Any) => {
      void at.left.set(4)
      const was = await no(batch([{ key: ['tea', 'a'], value: 1 }, { key: ['tea', 'left'], value: op.incr(-9, { min: 0 }) }, { key: ['tea', 'b'], value: 2 }]))
      await at.c.set(3)
      return was
    } },
  }
  assert.equal(await kept({ methods, check: (next) => next === undefined || next.left >= 0 || 'none left' }, { tea: { left: 5, tags: [], note: 'x' } }, async ({ tea }) => {
    await tea.ops(2)
    assert.deepEqual([await no(tea.low()), await no(tea.over())], ['conflict', 'none left'])
    await tea.guards()
    await tea.many()
  }), `ops
{ "set": ["tea"], "path": ["left"], "value": -2, "op": "incr", "min": 0, "result": 3 },
[
  { "set": ["tea"], "path": ["tags"], "value": ["new", "old"], "op": "push", "result": 2 },
  { "set": ["tea"], "value": { "by": "ann" }, "op": "merge" },
  { "remove": ["tea"], "path": ["note"] },
  {
    "check": ["tea"],
    "found": { "value": { "left": 5, "tags": [], "note": "x" }, "version": "11" },
    "leaves": { "value": { "left": 3, "tags": ["new", "old"], "by": "ann" }, "own": true }
  }
],
{ "returned": 3 }

low
{ "set": ["tea"], "path": ["left"], "value": -9, "op": "incr", "min": 0, "refused": "conflict", "current": "17" },
{ "refused": "conflict" }

over
{ "set": ["tea"], "path": ["left"], "value": -1 },
{
  "check": ["tea"],
  "found": { "value": { "left": 3, "tags": ["new", "old"], "by": "ann" }, "version": "17" },
  "leaves": { "value": { "left": -1, "tags": ["new", "old"], "by": "ann" }, "own": true }
},
{ "refused": "rule", "reason": "none left" }

guards
{ "read": ["tea"], "value": { "left": 3, "tags": ["new", "old"], "by": "ann" }, "version": "17" },
[
  {
    "set": ["tea"],
    "value": { "left": 3, "tags": ["new", "old"], "by": "ann", "seen": 1 },
    "if": { "version": "17" },
    "ttl": 3600000
  },
  { "set": ["tea"], "path": ["left"], "value": 7, "if": { "equals": 8 }, "refused": "conflict", "current": "17" }
],
{ "read": ["tea"], "path": ["by", "first"], "reaches": "ann", "left": 1, "own": true },
{ "read": ["tea"], "path": ["gone"], "none": true, "own": true },
{
  "check": ["tea"],
  "found": { "value": { "left": 3, "tags": ["new", "old"], "by": "ann" }, "version": "17" },
  "leaves": { "value": { "left": 3, "tags": ["new", "old"], "by": "ann", "seen": 1 }, "own": true }
},
{ "returned": ["conflict", "bad-arg", { "$undefined": true }, { "$undefined": true }] }

many
[
  { "set": ["tea"], "path": ["left"], "value": 4 },
  { "set": ["tea"], "path": ["a"], "value": 1, "dropped": true },
  { "set": ["tea"], "path": ["left"], "value": -9, "op": "incr", "min": 0, "refused": "conflict", "current": "1B" },
  { "set": ["tea"], "path": ["b"], "value": 2, "dropped": true }
],
{ "set": ["tea"], "path": ["c"], "value": 3 },
{
  "check": ["tea"],
  "found": { "value": { "left": 3, "tags": ["new", "old"], "by": "ann", "seen": 1 }, "version": "1B" },
  "leaves": { "value": { "left": 4, "tags": ["new", "old"], "by": "ann", "seen": 1, "c": 3 }, "own": true }
},
{ "returned": "conflict" }`)
})

test('a method on a partition: a room is read as the rows in it, and the check sees each one it changed', async () => {
  const methods = {
    tidy: { at: 'partition', run: async (_: unknown, { at }: Any) => {
      const all = Object.entries(await at.get() as Record<string, { n: number }>)
      for (const [k, { n }] of all) void (n < 2 ? at[k].remove() : at[k].n.set(n + 1))
      void at.sum.set({ n: all.length })
      return Object.keys(await at.get()).length
    } },
    empty: { at: 'partition', run: async (_: unknown, { at }: Any) => at.get() },
  }
  assert.equal(await kept({ rows: 'grouped', methods, check: () => true }, { a: { x: { n: 1 }, y: { n: 2 } } }, async (data) => { await data.a.tidy(); await data.b.empty() }), `tidy
{
  "read": ["a"],
  "rows": [
    { "row": ["a", "x"], "value": { "n": 1 }, "version": "11" },
    { "row": ["a", "y"], "value": { "n": 2 }, "version": "12" }
  ]
},
[
  { "remove": ["a", "x"] },
  { "set": ["a", "y"], "path": ["n"], "value": 3 },
  { "set": ["a", "sum"], "value": { "n": 2 } },
  {
    "read": ["a"],
    "rows": [
      { "row": ["a", "y"], "value": { "n": 3 }, "own": true },
      { "row": ["a", "sum"], "value": { "n": 2 }, "own": true }
    ]
  }
],
[
  { "check": ["a", "x"], "found": { "value": { "n": 1 }, "version": "11" }, "leaves": { "none": true } },
  {
    "check": ["a", "y"],
    "found": { "value": { "n": 2 }, "version": "12" },
    "leaves": { "value": { "n": 3 }, "own": true }
  },
  { "check": ["a", "sum"], "found": { "none": true }, "leaves": { "value": { "n": 2 }, "own": true } }
],
{ "returned": 2 }

empty
{ "read": ["b"], "rows": [] },
{ "returned": {} }`)
})

test('a method on the whole table: each step is what it did once it was told something, and each answer is beside its ask', async () => {
  const methods = {
    sell: { at: 'row', run: async (n: number, { at }: Any) => { const { left } = await at.get(); if (left < n) throw new Error(`only ${left} left`) } },
    slow: async (ms: number, { data }: Any) => { await no(data.clock.get({ when: (v: unknown) => v === 'never', timeout: `${ms}ms` })); return ms },
    race: async (_: unknown, { data }: Any) => { const two = [data.slow(50), data.slow(10)]; return [await Promise.race(two), ...await Promise.all(two)] },
    late: async (_: unknown, { data }: Any) => data.slow(200, { timeout: '50ms' }).catch(async (e: Any) => { await data.tea.note.set('late'); return e.code }),
    asks: async (_: unknown, { data, batch, now, id }: Any) => {
      const was = await no(data.tea.sell(9)), acks = await batch([{ key: ['tea', 'left'], value: op.incr(1) }, { key: ['tea', 'note'], value: 'x' }])
      const bad = await no(batch([{ key: ['tea', 'left'], value: 1 }, { key: ['tea', 'left'], value: op.incr(-9, { min: 0 }) }]))
      const { value } = await data.tea.left.set(op.incr(2, { max: 99 }))
      await data.tea.note.remove()
      await data.milk.touch({ ttl: '1m' })
      await data.cup.set((c: Any) => ({ n: (c?.n ?? 0) + 1 }))
      return [was, acks.length, bad, value, Object.keys(await data.get()).length, now() > 0, id().length]
    },
    waits: async (_: unknown, { data }: Any) => [await no(data.tea.get({ when: (t: Any) => t.left > 1000, timeout: '30ms' })), await data.none.get()],
  }
  assert.equal(await kept({ methods }, { tea: { left: 5 }, milk: { left: 1 } }, async (data) => { for (const m of ['race', 'late', 'asks', 'waits']) await data[m]() }), `race
[{ "call": [], "method": "slow", "arg": 50, "ask": 1 }, { "call": [], "method": "slow", "arg": 10, "ask": 2 }],
{ "ms": 10, "answer": 2, "returned": 10 },
[{ "ms": 50, "answer": 1, "returned": 50 }, { "returned": [10, 50, 10] }]

slow
[{ "ms": 50, "waited": 1, "refused": "timeout" }, { "returned": 50 }]

slow
[{ "ms": 10, "waited": 1, "refused": "timeout" }, { "returned": 10 }]

late
{ "call": [], "method": "slow", "arg": 200, "unanswered": true },
{ "ms": 50, "set": ["tea"], "path": ["note"], "value": "late", "version": "12" },
{ "returned": "timeout" }

slow [{"waits":1}]

asks [{"time":"2030-01-01T00:00:00.100Z"},{"id":"01Q3DCBD345EXHPQ5RX4HHFQGD"}]
{ "call": ["tea"], "method": "sell", "arg": 9, "threw": "only 5 left" },
{
  "batch": [
    { "set": ["tea"], "path": ["left"], "value": 1, "op": "incr", "version": "14", "result": 6 },
    { "set": ["tea"], "path": ["note"], "value": "x", "version": "15" }
  ]
},
{
  "batch": [
    { "set": ["tea"], "path": ["left"], "value": 1 },
    { "set": ["tea"], "path": ["left"], "value": -9, "op": "incr", "min": 0 }
  ],
  "refused": "conflict",
  "current": "15",
  "item": 1
},
{ "set": ["tea"], "path": ["left"], "value": 2, "op": "incr", "max": 99, "version": "16", "result": 8 },
{ "remove": ["tea"], "path": ["note"], "version": "17" },
{ "set": ["milk"], "op": "touch", "ttl": 60000, "version": "12" },
[
  { "waited": 1 },
  { "read": ["cup"], "none": true },
  { "set": ["cup"], "value": { "n": 1 }, "if": "absent", "version": "11" }
],
[
  { "waited": 2 },
  {
    "read": [],
    "rows": [
      { "row": ["tea"], "value": { "left": 8 }, "version": "17" },
      { "row": ["milk"], "value": { "left": 1 }, "version": "12" },
      { "row": ["cup"], "value": { "n": 1 }, "version": "11" }
    ]
  },
  { "returned": ["only 5 left", 2, "conflict", 8, 3, true, 26] }
]

sell
{ "read": ["tea"], "value": { "left": 5, "note": "late" }, "version": "12" },
{ "threw": "only 5 left" }

waits
[
  { "ms": 30, "waited": 1, "refused": "timeout" },
  { "read": ["none"], "none": true },
  { "returned": ["aborted", { "$undefined": true }] }
]`)
})

test('a clash, no answer, and a refusal by its server are in the file, and the page\'s example is one', async () => {
  const methods = {
    sell: { at: 'row', run: async (n: number, { at }: Any) => { const { left } = await at.get(); if (left < n) throw new Error(`only ${left} left`); await at.left.set(left - n); return left - n } },
    asks: async (_: unknown, { data }: Any) => no(data.tea.set({ left: 1 })),
  }
  const file = (rest: string): string => `{
  "fero": "a saved call",
  "form": 1,
  "table": "shop",
${rest}
  ]
}
`
  const sell = '  "row": ["tea"],\n  "method": "sell",\n  "arg": 1,\n  "steps": [\n', asks = '  "method": "asks",\n  "steps": [\n'
  const files: readonly (readonly [string, unknown?])[] = [
    // Another write came between, and it ran again.
    [file(`${sell}    { "read": ["tea"], "value": { "left": 5 }, "version": "11" },
    [{ "set": ["tea"], "path": ["left"], "value": 4 }, { "clash": true }],
    { "read": ["tea"], "value": { "left": 3 }, "version": "12" },
    { "set": ["tea"], "path": ["left"], "value": 2 },
    { "returned": 2 }`)],
    // The table's check is asked with the rows; so is the clash.
    [file(`${sell}    { "read": ["tea"], "value": { "left": 5 }, "version": "11" },
    { "set": ["tea"], "path": ["left"], "value": 4 },
    [{ "check": ["tea"] }, { "clash": true }],
    { "read": ["tea"], "none": true },
    { "threw": "Cannot destructure property 'left' of '(intermediate value)' as it is undefined." }`), () => true],
    // Its server told it nothing more.
    [file(`${sell}    [{ "read": ["tea"] }, { "unanswered": true }]`)],
    [file(`${asks}    { "set": ["tea"], "value": { "left": 1 }, "refused": "backpressure", "retryAfter": 200 },
    { "returned": "backpressure" }`)],
    [/```json\n(\{\n  "fero".*?\n\}\n)```/s.exec(readFileSync(new URL('../DESIGN.md', import.meta.url), 'utf8'))?.[1] ?? 'no example in the page'],
  ]
  for (const [text, check] of files) await alone(async (client) => {
    const { saved, differs } = await runs(cutOf(savedIn(text)), codeOf(methods, check), { client, patience: 50 })
    assert.equal(differs, null, text)
    assert.equal(textOf(fileOf(saved)), text)
    assert.equal(textOf(fileIn(text)), text)
  })
})

test('the story of a batch a method asked has each write\'s own version, and what each op came to', () => {
  const batch = [{ set: ['tea'], path: ['left'], value: 1, op: 'incr', version: '14', result: 6 }, { set: ['tea'], path: ['note'], value: 'x', version: '15' }]
  const made = (steps: readonly Act[]): unknown => stepsOf(callOf({ table: 'shop', method: 'asks', steps }), null).flatMap((s) => (s.what === 'made' ? [[s.changes.map((c) => c.version), s.returned]] : []))
  assert.deepEqual(made([{ batch }, { done: true }]), [[['14', '15'], [6, undefined]]])
})

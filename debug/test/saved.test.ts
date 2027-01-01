// A saved call (debug/DESIGN.md 2.5, 5 bars 2 and 6): each call of the test world's `methods` seeds
// runs again the same from its file's text and nothing else; the file holds each value a row may,
// and no server's address.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { Sim, loadModule, modulePath } from '../../world/wasm.ts'
import { replayAlone } from '../../world/calls.ts'
import { readArgs } from '../../world/options.ts'
import { Runner } from '../../world/runner.ts'
import type { SeedTrace } from '../../world/tape.ts'
import { again } from '../again.ts'
import { type Cut, hasEnd } from '../cut.ts'
import { hide, valuesOf } from '../hide.ts'
import { alone } from '../host.ts'
import { type Code, type Host, type Played, play } from '../play.ts'
import { type Saved, cutOf, keep, save, savedIn, textOf } from '../saved.ts'

const module = loadModule(modulePath())

/** The trace of one `methods` seed. */
const traceOf = async (threads: string, seed: number): Promise<SeedTrace> => {
  const r = new Runner(module, readArgs(['--threads', threads], {}))
  try {
    await r.load()
    await r.seed('methods', seed)
    return r.tapes.trace as SeedTrace
  } finally {
    r.close()
  }
}

for (const [threads, seed] of [['group', 7], ['shared2', 9]] as const) test(`each call of methods seed ${seed} under ${threads} runs again from its file alone`, async () => {
  const trace = await traceOf(threads, seed)
  const one = new Map<string, string>(), sizes: number[] = [], took = { looked: 0, rows: 0 }
  const red = await replayAlone(new Sim(module), trace, async (call, code, host): Promise<Played> => {
    const kept = keep(call), first = await play(kept.call, code, host)
    assert.equal(first.differs, null)
    const { saved } = await save(call, code, host)
    // The plain form does for each of these; the whole one must too.
    assert.ok(saved.plain)
    for (const s of [kept.saved, saved]) {
      const text = textOf(s), back = savedIn(text)
      assert.deepEqual(back, s)
      assert.equal(textOf(back), text)
      const again = await play(cutOf(back), code, host)
      assert.equal(again.differs, null)
      if (!s.plain) assert.deepEqual(again, first)
    }
    const text = textOf(saved)
    sizes.push(text.length)
    one.set(call.method, text)
    took.looked += saved.looked.length
    took.rows += saved.looked.reduce((n, x) => n + x.found.length, 0)
    return first
  })
  assert.equal(red.red, null)
  // One of each method runs in a process of its own, which has the file and the app's code alone.
  const dir = mkdtempSync(path.join(os.tmpdir(), 'fero-saved-')), app = path.join(dir, 'app.ts')
  const of = (file: string): string => JSON.stringify(new URL(file, import.meta.url).href)
  writeFileSync(app, `import { fero } from ${of('../../server/index.ts')}
import { worldTables } from ${of('../../world/calls.ts')}
await fero('totals', { server: true, methods: Object.fromEntries(Object.entries(worldTables('totals') ?? {}).map(([k, run]) => [k, { at: 'any', run }])) })
`)
  try {
    assert.ok(one.size > 5)
    await Promise.all([...one].map(async ([method, text]) => {
      const file = path.join(dir, `${method}.case`)
      writeFileSync(file, text)
      const { now, lacks, ...ran } = await again(file, app)
      assert.deepEqual(ran, { differs: null, reached: [], threw: null, repeats: true }, method)
      // One its server ended before is run on.
      assert.ok(hasEnd(savedIn(text)) ? now === null && lacks.length === 0 : now !== null, method)
    }))
  } finally {
    rmSync(dir, { recursive: true })
  }
  sizes.sort((a, b) => a - b)
  assert.ok(sizes.length > 30 && took.looked > 5 && took.rows > 3, JSON.stringify({ calls: sizes.length, ...took, sizes }))
})

test('a file holds each value a row may, and says when it is none', () => {
  const value = {
    none: undefined, int: 2n ** 63n, minus: -0, nan: Number.NaN, far: -Infinity, bytes: new Uint8Array([0, 255, 7]),
    $own: { $int: '5' }, list: [1, [undefined], { a: null }], ['__proto__']: 'its own', text: 'a\u2028"b',
  }
  const s = { arg: value, looked: [], turns: [] } as unknown as Saved
  const back = savedIn(textOf(s)) as unknown as { arg: typeof value }
  assert.deepEqual(back.arg, value)
  assert.ok(Object.is(back.arg.minus, -0) && Object.hasOwn(back.arg, '__proto__'))
  assert.throws(() => savedIn('{'), /^Error: not a saved call: /)
  assert.throws(() => savedIn('{"a":1}'), /it does not say it is one/)
  assert.throws(() => savedIn('{"fero":"a saved call","form":2}'), /form 2, and this fero reads form 1/)
  assert.throws(() => savedIn('null'), /not a saved call/)
  assert.ok((cutOf(s) as Cut).read(0, 9, { form: 'count' }) === undefined)
})

const PAY = `{
  "fero": "a saved call",
  "form": 1,
  "table": "orders",
  "on": ["o12"],
  "method": "pay",
  "arg": {"card":"4242-4242","amount":1299,"note":"for Ann","gift":true},
  "turns": [
    {"did":[{"question":{"first":true,"end":{"code":0,"value":"1299 by 4242-4242"},"writes":[{"rows":["o12"],"value":{"paid":1299,"by":"4242-4242"}}]}}]},
    {"told":[{"said":{"said":"stands","results":[{"$undefined":true}],"rows":[]}}]}
  ]
}
`
type Pay = { card: string, amount: number }
const pays = (least: number): Code => ({
  check: null,
  methods: {
    pay: {
      at: 'row',
      run: (arg, ctx) => {
        const { card, amount } = arg as Pay
        if (!/^\d{4}-\d{4}$/.test(card) || amount < least) throw new Error(`no ${card}`)
        void (ctx.at as unknown as { set(row: unknown): void }).set({ paid: amount, by: card })
        return `${amount} by ${card}`
      },
    },
  } as Code['methods'],
})
const host: Host = { client: () => { throw new Error('a call on a row has no client') }, patience: 100 }

test('a hidden value is nowhere in the file, and the call says when it mattered', async () => {
  const call = cutOf(savedIn(PAY))
  const open = await save(call, pays(0), host)
  assert.deepEqual(Object.fromEntries(valuesOf(open.saved)), {
    row: ['o12'], card: ['4242-4242'], amount: [1299], note: ['for Ann'], gift: [true], value: ['1299 by 4242-4242'], paid: [1299], by: ['4242-4242'],
  })
  const card = await save(call, pays(0), host, ['card', 'note'])
  assert.equal(card.hidden, null)
  const text = textOf(card.saved)
  assert.ok(!/4242|Ann/.test(text) && text.includes('"0000-0000"') && text.includes('"xxx Xxx"') && text.includes('1299 by 0000-0000'), text)
  // A stand-in the handler counts otherwise, which the run with it shows.
  const amount = await save(call, pays(1000), host, ['amount'])
  assert.ok(!textOf(amount.saved).includes('1299'))
  assert.equal(amount.hidden?.what, 'question 1: its end')
  await assert.rejects(save(call, pays(0), host, ['cvc']), /^Error: the call holds no cvc: it holds row, card, amount, note, gift, value, paid, by$/)
  await assert.rejects(save(call, pays(0), host, ['gift']), /gift is true: a true or false has no stand-in/)
  // With other code than it ran with it is kept as it ran, and what a hidden value does is not known.
  const mended = await save(call, pays(2000), host, ['card'])
  assert.deepEqual([mended.same, mended.hidden, textOf(mended.saved)], [false, null, textOf((await save(call, pays(0), host, ['card'])).saved)])
})

/** A call on the root that waits for a clock of its own, and then reads a row: the read after 4 takes, or later, once what it waited for had come. */
const LATE = (given: string, told: string, takes: number): string => `{
  "fero": "a saved call",
  "form": 1,
  "table": "stock",
  "method": "late",
  "given": [${given}],
  "turns": [{"time":1}, {"time":5,"from":9,"takes":9,"told":[${told}],"did":[{"end":{"value":7}}]}],
  "looked": [{"takes":${takes},"one":true,"of":["tea"],"found":[{"key":["tea"],"at":{"epoch":0,"seq":1},"value":{"left":7}}]}]
}`

test('a handler that waits for its own clock reads what its run read then', async () => {
  const late = { check: null, methods: { late: { at: 'any', run: async (_, ctx) => {
    await new Promise((ok) => { setTimeout(ok, 3) })
    return (await (ctx.data as unknown as { tea: { get(): Promise<{ left: number }> } }).tea.get()).left
  } } } } satisfies Code
  await alone(async (client) => {
    for (const text of [LATE('', '', 4), LATE('{"kind":"waits","read":1},{"kind":"ended","read":1,"trips":0,"code":0}', '{"ended":{"read":1,"code":0}}', 9)]) {
      assert.equal((await play(cutOf(savedIn(text)), late, { client, patience: 200 })).differs, null)
    }
  })
})

test('a handler that its server ended as it waited does not go on, however slow its run again is', async () => {
  const ended = `{
    "fero": "a saved call", "form": 1, "table": "stock", "on": ["tea"], "method": "slow",
    "turns": [
      {"did":[{"question":{"first":true,"end":{"code":54,"value":"the method was called on a row and waits for something outside its own reads and writes: do that work in a method called on the root, or write down in the row what is to be done"}}}]},
      {"told":[{"said":{"said":"stands","results":[],"rows":[]}}]}
    ]
  }`
  const slow = { check: null, methods: { slow: { at: 'row', run: async (_, ctx) => {
    const waits = new Promise((ok) => { setTimeout(ok, 1) })
    // What it waits for has come before anything else gets a turn.
    for (const from = performance.now(); performance.now() - from < 5;);
    await waits
    void (ctx.at as unknown as { set(row: unknown): void }).set({ left: 1 })
  } } } } satisfies Code
  assert.equal((await play(cutOf(savedIn(ended)), slow, host)).differs, null)
})

test('two hidden values stay two, and none becomes one the call has', () => {
  const s = { arg: { who: ['ann', 'bob'], other: 'xxx', n: 0, big: -5n, raw: new Uint8Array([9, 9]) }, turns: [], looked: [] } as unknown as Saved
  assert.deepEqual((hide(s, ['who', 'n', 'big', 'raw']) as unknown as { arg: unknown }).arg, { who: ['xxa', 'xxb'], other: 'xxx', n: 1, big: -1n, raw: new Uint8Array([0, 0]) })
  // A short text is hidden where it stands alone; a longer one, and a long number, inside others too.
  const t = { arg: { a: 'tea', b: 'green tea', c: 'green tea, 20 g of 1250', d: 1250 }, turns: [], looked: [] } as unknown as Saved
  assert.deepEqual((hide(t, ['a', 'b', 'd']) as unknown as { arg: unknown }).arg, { a: 'xxx', b: 'xxxxx xxx', c: 'xxxxx xxx, 20 g of 1', d: 1 })
})

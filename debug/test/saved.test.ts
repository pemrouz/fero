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
import type { Turn } from '../cut.ts'
import { fileIn, textOf } from '../file.ts'
import { hide, valuesOf } from '../hide.ts'
import { alone } from '../host.ts'
import { again } from '../index.ts'
import { type Code, type Host, type Played, play } from '../play.ts'
import type { Said } from '../questions.ts'
import { cutOf, save, savedIn } from '../saved.ts'
import { didOf, stepsOf } from '../tries.ts'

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

for (const [threads, seed] of [['group', 13], ['shared2', 9]] as const) test(`each call of methods seed ${seed} under ${threads} runs again from its file alone`, async () => {
  const trace = await traceOf(threads, seed)
  const one = new Map<string, string>(), sizes: number[] = [], took = { looked: 0, rows: 0 }, told = new Set<string>()
  const red = await replayAlone(new Sim(module), trace, async (call, code, host): Promise<Played> => {
    const { file, ...rest } = await save(call, code, host), text = textOf(file), back = savedIn(text)
    assert.deepEqual(rest, { same: true, differs: null })
    assert.equal(textOf(fileIn(text)), text)
    // Of what it did, nothing is lost; of how its server asked it, all.
    assert.deepEqual([stepsOf(back, null), didOf(back)], [stepsOf(call, null), didOf(call)])
    sizes.push(text.length)
    one.set(call.method, text)
    took.looked += back.looked.length
    took.rows += back.looked.reduce((n, x) => n + x.found.length, 0)
    for (const t of call.turns) for (const x of t.told) if (x.kind === 'said') told.add(x.said.said)
    return play(call, code, host)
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
      const { then, now, lacks, ...ran } = await again(file, app)
      assert.deepEqual(ran, { same: true, differs: null, reached: [], threw: null, repeats: true, printed: '' }, method)
      // One its server ended before is run on.
      if (then.end === null) assert.notEqual(now.end, null, method)
      else assert.deepEqual([now, lacks], [then, []], method)
    }))
  } finally {
    rmSync(dir, { recursive: true })
  }
  sizes.sort((a, b) => a - b)
  assert.ok(sizes.length > 30 && took.looked > 5 && took.rows > 3 && told.size > 1, JSON.stringify({ calls: sizes.length, ...took, told: [...told], sizes }))
})

test('a question asked again, for want of room or behind a call that ran again, is in no file', async () => {
  const call = cutOf(savedIn(PAY)), [asked, answered] = call.turns as [Turn, Turn], told = (said: Said): Turn => ({ ...asked, told: [{ kind: 'said', said }] })
  const short = told({ said: 'short', room: 9 }), skipped = told({ said: 'skipped' })
  for (const turns of [[asked, short, answered], [asked, skipped, short, answered]]) {
    const { file, same } = await save({ ...call, plain: false, turns }, pays(0), host)
    assert.deepEqual([same, textOf(file)], [true, PAY])
  }
})

test('a file holds each value a row may, and says when it is none', () => {
  const value = {
    none: undefined, int: 2n ** 63n, minus: -0, nan: Number.NaN, far: -Infinity, bytes: new Uint8Array([0, 255, 7]),
    $own: { $int: '5' }, list: [1, [undefined], { a: null }], ['__proto__']: 'its own', text: 'a\u2028"b',
  }
  const back = fileIn(textOf({ arg: value, steps: [] })) as unknown as { arg: typeof value }
  assert.deepEqual(back.arg, value)
  assert.ok(Object.is(back.arg.minus, -0) && Object.hasOwn(back.arg, '__proto__'))
  assert.throws(() => savedIn('{'), /^Error: not a saved call: /)
  assert.throws(() => savedIn('{"a":1}'), /it does not say it is one/)
  assert.throws(() => savedIn('{"fero":"a saved call","form":2}'), /form 2, and this fero reads form 1/)
  assert.throws(() => savedIn('null'), /not a saved call/)
  assert.throws(() => savedIn('{"fero":"a saved call","form":1}'), /it has no steps/)
})

const PAY = `{
  "fero": "a saved call",
  "form": 1,
  "table": "orders",
  "row": ["o12"],
  "method": "pay",
  "arg": { "card": "4242-4242", "amount": 1299, "note": "for Ann", "gift": true },
  "steps": [
    [{ "set": ["o12"], "value": { "paid": 1299, "by": "4242-4242" } }, { "returned": "1299 by 4242-4242" }]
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
  assert.deepEqual(Object.fromEntries(valuesOf(open.file)), {
    row: ['o12'], card: ['4242-4242'], amount: [1299], note: ['for Ann'], gift: [true], paid: [1299], by: ['4242-4242'], returned: ['1299 by 4242-4242'],
  })
  const card = await save(call, pays(0), host, ['card', 'note'])
  assert.deepEqual([card.same, card.differs], [true, null])
  const text = textOf(card.file)
  assert.ok(!/4242|Ann/.test(text) && text.includes('"0000-0000"') && text.includes('"xxx Xxx"') && text.includes('1299 by 0000-0000'), text)
  // A stand-in the handler counts otherwise, which the run with it shows.
  const amount = await save(call, pays(1000), host, ['amount'])
  assert.ok(!textOf(amount.file).includes('1299'))
  assert.equal(amount.differs?.what, 'its end')
  await assert.rejects(save(call, pays(0), host, ['cvc']), /^Error: the call holds no cvc: it holds row, card, amount, note, gift, paid, by, returned$/)
  await assert.rejects(save(call, pays(0), host, ['gift']), /gift is true: a true or false has no stand-in/)
  // With other code than it ran with it is kept as it ran, and what a hidden value does is not known.
  const mended = await save(call, pays(2000), host, ['card', 'note'])
  assert.deepEqual([mended.same, mended.differs, textOf(mended.file)], [null, null, text])
})

/** A call on the root that waits for a clock of its own and then reads a row, with its `steps`. */
const late = (steps: string): string => `{ "fero": "a saved call", "form": 1, "table": "stock", "method": "late", "steps": [${steps}] }`

test('a handler that waits for its own clock reads what its run read then', async () => {
  const code = { check: null, methods: { late: { at: 'any', run: async (_, ctx) => {
    await new Promise((ok) => { setTimeout(ok, 3) })
    return (await (ctx.data as unknown as { tea: { get(): Promise<{ left: number }> } }).tea.get()).left
  } } } } satisfies Code
  const read = '{ "read": ["tea"], "value": { "left": 7 }, "version": "11" }', end = '{ "ms": 4, "returned": 7 }'
  await alone(async (client) => {
    for (const text of [late(`${read}, ${end}`), late(`[{ "ms": 4, "waited": 1 }, ${read}, { "returned": 7 }]`)]) {
      assert.equal((await play(cutOf(savedIn(text)), code, { client, patience: 200 })).differs, null, text)
    }
  })
})

test('a handler that waited long by its own clock is waited for as long again, and no longer than it waits', async () => {
  const sleeps = (ms: number, more = ''): Code => ({ check: null, methods: { late: { at: 'any', run: async () => {
    await new Promise((ok) => { setTimeout(ok, ms) })
    return `7${more}`
  } } } })
  const slept = cutOf(savedIn(late('{ "ms": 300, "returned": "7" }')))
  await alone(async (client) => {
    const run = async (code: Code): Promise<string | undefined> => (await play(slept, code, { client, patience: 5 })).differs?.what
    assert.deepEqual([await run(sleeps(300)), await run(sleeps(300, '!')), await run(sleeps(1000))], [undefined, 'its end', 'its end, which it does not come to now'])
  })
})

test('a handler that its server ended as it waited does not go on, however slow its run again is', async () => {
  const ended = `{
    "fero": "a saved call", "form": 1, "table": "stock", "row": ["tea"], "method": "slow",
    "steps": [{ "refused": "rule-timeout", "reason": "the method was called on a row and waits for something outside its own reads and writes: do that work in a method called on the root, or write down in the row what is to be done" }]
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
  const hidden = (arg: unknown, names: string[]): unknown => hide({ arg, steps: [] }, names)['arg']
  assert.deepEqual(hidden({ who: ['ann', 'bob'], other: 'xxx', n: 0, big: -5n, raw: new Uint8Array([9, 9]) }, ['who', 'n', 'big', 'raw']), { who: ['xxa', 'xxb'], other: 'xxx', n: 1, big: -1n, raw: new Uint8Array([0, 0]) })
  // A short text is hidden where it stands alone; a longer one, and a long number, inside others too.
  assert.deepEqual(hidden({ a: 'tea', b: 'green tea', c: 'green tea, 20 g of 1250', d: 1250 }, ['a', 'b', 'd']), { a: 'xxx', b: 'xxxxx xxx', c: 'xxxxx xxx, 20 g of 1', d: 1 })
})

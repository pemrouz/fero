// A saved call (debug/DESIGN.md 2.5, 5 bars 2 and 6): each call of the test world's `methods` seeds
// runs again the same from its file's text and nothing else; the file holds each value a row may,
// and no server's address.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Sim, loadModule, modulePath } from '../../world/wasm.ts'
import { replayAlone } from '../../world/calls.ts'
import { readArgs } from '../../world/options.ts'
import { Runner } from '../../world/runner.ts'
import type { SeedTrace } from '../../world/tape.ts'
import type { Cut } from '../cut.ts'
import { type Played, play } from '../play.ts'
import { type Saved, cutOf, keep, plain, savedIn, textOf } from '../saved.ts'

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
  const sizes: number[] = [], took = { looked: 0, rows: 0 }
  const red = await replayAlone(new Sim(module), trace, async (call, code, host): Promise<Played> => {
    const kept = keep(call)
    const first = await play(kept.call, code, host)
    assert.equal(first.differs, null)
    // Whole, and plain: with its handler's own acts alone.
    for (const s of [kept.saved, plain(kept.saved)]) {
      const text = textOf(s), back = savedIn(text)
      assert.deepEqual(back, s)
      assert.equal(textOf(back), text)
      const again = await play(cutOf(back), code, host)
      assert.equal(again.differs, null)
      if (!s.plain) {
        assert.deepEqual(again, first)
        continue
      }
      sizes.push(text.length)
      took.looked += back.looked.length
      took.rows += back.looked.reduce((n, x) => n + x.found.length, 0)
    }
    return first
  })
  assert.equal(red.red, null)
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
  assert.ok((cutOf(s) as Cut).read(0, { form: 'count' }) === undefined)
})

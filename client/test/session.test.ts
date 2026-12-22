// N1 (spec/SURFACE.md 5.12, item 3): a stream's rising lists of numbers, read against a plain
// model of them. A session's stream and a caller's each take or are given numbers in three slots
// of two resources, settle them in a drawn order, some as holes, with new lives between; after
// each step `open`, `before` and `floor` read as the model reads them. Seeded, so every run
// draws the same steps. Planted: `add` putting a number first; the made list left out.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Stream } from '../src/session.ts'

/** A fixed draw: a linear congruential generator, so every run is the same. */
const draws = (seed: number): ((n: number) => number) => {
  let x = seed
  return (n) => {
    x = (x * 1103515245 + 12345) % 2147483648
    return Math.floor((x / 2147483648) * n)
  }
}

/** One resource's slot, as the model keeps it: plain sorted lists. */
interface Model { last: bigint, open: bigint[], made: bigint[] }

const sorted = (xs: bigint[]): bigint[] => [...xs].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0))

test('N1: a stream\'s open numbers, the number before and the floor read as a plain model of its lists (spec/SURFACE.md 5.12, item 3)', () => {
  const RES = ['orders', 'stock']
  const SLOTS = [0, 7, 4095]
  for (const given of [false, true]) {
    const draw = draws(given ? 91 : 17)
    const s = new Stream(given ? 1n << 40n : 5n, given)
    let id = s.id
    let model = new Map<string, Model>()
    const at = (res: string, slot: number): Model => {
      const k = `${res}/${slot}`
      let m = model.get(k)
      if (m === undefined) {
        m = { last: 0n, open: [], made: [] }
        model.set(k, m)
      }
      return m
    }
    let checks = 0
    for (let step = 0; step < 4000; step++) {
      const res = RES[draw(RES.length)]!
      const slot = SLOTS[draw(SLOTS.length)]!
      const m = at(res, slot)
      const roll = draw(100)
      if (roll < 50) {
        // A new number: taken by the session, given by the caller past the last with a gap.
        const n = given ? m.last + 1n + BigInt(draw(3)) : m.last + 1n
        if (given) s.give(res, slot, n)
        else assert.equal(s.take(res, slot), n)
        m.last = n
        m.open = sorted([...m.open, n])
        m.made = sorted([...m.made, n])
      } else if (roll < 95 && m.open.length > 0) {
        // One open number settles, a hole one time in four.
        const n = m.open[draw(m.open.length)]!
        const hole = draw(4) === 0
        s.settle(res, slot, n, hole)
        m.open = m.open.filter((x) => x !== n)
        if (hole) m.made = m.made.filter((x) => x !== n)
        const low = m.open[0]
        const below = m.made.filter((x) => low === undefined || x < low)
        m.made = [...below.slice(-1), ...m.made.filter((x) => low !== undefined && x >= low)]
      } else if (roll >= 99) {
        // A new life: a session takes a new id; a caller's stream keeps its own.
        id = given ? id : id + 1n
        s.newLife(id)
        model = new Map()
      }
      // Each slot read as the model reads it.
      for (const r of RES) {
        for (const sl of SLOTS) {
          const want = at(r, sl)
          assert.deepEqual(s.open(r, sl), want.open, `step ${step}: ${r}/${sl} open`)
          for (const n of [want.last + 1n, ...want.made, ...want.open]) {
            const before = want.made.filter((x) => x < n).at(-1) ?? 0n
            assert.equal(s.before(r, sl, n), before, `step ${step}: ${r}/${sl} before ${n}`)
            const low = want.open[0]
            assert.equal(s.floor(r, sl, n), low !== undefined && low < n ? low : n, `step ${step}: ${r}/${sl} floor ${n}`)
            checks++
          }
        }
      }
    }
    assert.ok(checks > 50_000, `${checks} reads checked`)
  }
})

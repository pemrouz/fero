// C5 (spec/READS.md): the state forms. Here so far: the state rule's table (`state-rule.1`, pick
// 11) over a callback and `get({ when })`, for writes at, below, above and beside each lens. A write at or below a
// lens gives it a change; above it, one only where its value changed, a new object counting;
// beside it, none.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type Step } from '../src/codec/change.ts'
import { switchAllOn, switchOff, offHits } from '../src/rule.ts'
import { Script, opened, settle, type Any } from './script.ts'
import { J, K } from './reading.ts'

/** The lenses of the table, by name: the root, K's row, and fields of it at depths 1 and 2. */
const LENSES = ['root', 'row', 'n', 'm', 'm.x'] as const
type Lens = typeof LENSES[number]
const lensOf = (f: Any, name: Lens): Any => (name === 'root' ? f.data : name === 'row' ? f.data[K] : name === 'n' ? f.data[K].n : name === 'm' ? f.data[K].m : f.data[K].m.x)

interface Write { readonly name: string, readonly rows: string[], readonly path: Step[], readonly value: unknown, readonly gives: readonly Lens[] }

/**
 * One write a row, in this order, from `{ n: 1, m: { x: 2 }, o: 3 }` on K. `gives` is the lenses
 * the write gives a change.
 */
const WRITES: readonly Write[] = [
  { name: 'at n', rows: [K], path: ['n'], value: 5, gives: ['root', 'row', 'n'] },
  { name: 'below m, at m.x', rows: [K], path: ['m', 'x'], value: 7, gives: ['root', 'row', 'm', 'm.x'] },
  // The row written whole with n changed: m is a new object, so it counts; m.x is 7 still.
  { name: 'above n, m and m.x; n changed', rows: [K], path: [], value: { n: 6, m: { x: 7 }, o: 3 }, gives: ['root', 'row', 'n', 'm'] },
  { name: 'beside n, m and m.x', rows: [K], path: ['o'], value: 9, gives: ['root', 'row'] },
  { name: 'another row', rows: [J], path: [], value: { n: 1 }, gives: ['root'] },
  // m written whole, its x as it was: above m.x, which is 7 still.
  { name: 'at m, above m.x; m.x unchanged', rows: [K], path: ['m'], value: { x: 7, y: 1 }, gives: ['root', 'row', 'm'] },
  { name: 'at m.x, the same value', rows: [K], path: ['m', 'x'], value: 7, gives: [] },
  { name: 'm removed: at m, above m.x', rows: [K], path: ['m'], value: undefined, gives: ['root', 'row', 'm', 'm.x'] },
]

/** A state form under test: made on a lens, it counts the commits it is given past its first. */
interface Form { readonly name: string, on(lens: Any, count: () => void): Promise<() => void> }

const CALLBACK: Form = {
  name: 'callback',
  async on(lens, count) {
    let first = true
    const h = lens.connect(() => { if (first) first = false; else count() })
    await h.ready
    return () => h.disconnect()
  },
}

/** `get({ when })`, whose test answers false, so it waits on: its signal ends it. */
const WHEN: Form = {
  name: 'when',
  async on(lens, count) {
    let first = true
    const ac = new AbortController()
    lens.get({ when: () => { if (first) first = false; else count(); return false }, signal: ac.signal }).catch(() => {})
    await settle()
    assert.equal(first, false, 'the test is called at ready')
    return () => { ac.abort() }
  },
}

/** Runs the table over `form`: each write, then what each lens was given, against `gives`. */
const table = async (form: Form): Promise<void> => {
  const s = new Script()
  const f: Any = await opened(s)
  s.put({ [K]: { n: 1, m: { x: 2 }, o: 3 } })
  const counts = new Map<Lens, number>()
  const ends: (() => void)[] = []
  for (const l of LENSES) {
    counts.set(l, 0)
    ends.push(await form.on(lensOf(f, l), () => counts.set(l, (counts.get(l) as number) + 1)))
  }
  await settle()
  for (const w of WRITES) {
    for (const l of LENSES) counts.set(l, 0)
    s.commit([{ type: w.value === undefined ? 'remove' : 'update', rows: w.rows, path: w.path, at: null, value: w.value }])
    await settle()
    const got = LENSES.filter((l) => (counts.get(l) as number) > 0)
    assert.deepEqual(got, [...w.gives], `${form.name}, ${w.name}`)
    for (const l of got) assert.equal(counts.get(l), 1, `${form.name}, ${w.name}: ${l} given once`)
  }
  for (const e of ends) e()
  assert.deepEqual(s.printed, [])
}

test('C5 the state rule\'s table over a callback and get({ when }): a write at or below a lens gives it a change, above it one where its value changed (a new object counts), beside it none (state-rule.1, .2; get.4)', async () => {
  await table(CALLBACK)
  await table(WHEN)
})

// Last in the file: a test that switches a rule off resets every rule after it.
test('C5 the state rule\'s marker bites: off, every commit counts, a write beside a lens too (state-rule.1)', async () => {
  try {
    switchOff('state-rule.1')
    // The first write is at n and beside m and m.x: off, m and m.x are given it.
    for (const form of [CALLBACK, WHEN]) {
      await assert.rejects(table(form), (e: Error) => e.message.startsWith(`${form.name}, at n\n`) && /\+ {3}'m\.x'/.test(e.message))
    }
    assert.ok(offHits() > 0, 'the marker was reached')
  } finally { switchAllOn() }
})

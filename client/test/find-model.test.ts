// Finding under seeded trouble (spec/HEAL.md 2.13): two directories that list what they like, late,
// twice over or not at all, servers that refuse a dial, refuse the check or hold another resource of
// the name, and links that drop. Once the trouble ends with one directory that lists a good server,
// the open resolves and a write settles, each within a bound (`soft-directory.8`, `.9`, `.10`,
// `.13`).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { open } from '../src/index.ts'
import { LOOK_MOST_MS } from '../src/find.ts'
import { Script, keyIn, settle, settled } from './script.ts'

/** A small seeded source (mulberry32): a whole number below `n`. */
const draws = (seed: number): ((n: number) => number) => {
  let x = seed
  return (n) => {
    x = (x + 0x6d2b79f5) | 0
    let t = Math.imul(x ^ (x >>> 15), 1 | x)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) % n
  }
}

const GOOD = ['a', 'b', 'c'] as const
/** Servers of no use: the dial is refused, the check is refused, the check names another id. */
const BAD = ['dead', 'wrong', 'other'] as const
const DIRS = ['d1', 'd2'] as const

/** One seed's run; whether its open resolved while the trouble lasted. */
const run = async (seed: number): Promise<boolean> => {
  const below = draws(seed)
  const s = new Script()
  s.auto.listings = false
  s.refuse.add('dead')
  s.wrongAt.add('wrong')
  s.otherIdAt.add('other')
  /** What each directory lists for `orders` now. */
  const lists = new Map<string, readonly string[]>()
  for (const d of DIRS) { s.directories.add(d); lists.set(d, []) }
  let answered = 0
  /** Answers each lookup not answered, but leaves the newest out now and then. */
  const answer = (hold: boolean): void => {
    const to = hold && below(3) === 0 ? s.lookups.length - 1 : s.lookups.length
    for (; answered < to; answered++) {
      const l = s.lookups[answered] as Script['lookups'][number]
      if (s.closed.includes(l.link) || s.refuse.has(l.address)) continue
      s.listing(l.link, l.number, l.name === 'orders' ? lists.get(l.address) ?? [] : ['a'])
    }
    s.flush()
    s.pump()
  }
  const p = open('orders', { rendezvous: DIRS }, s.client)
  s.pump()
  const some = (from: readonly string[]): string => from[below(from.length)] as string
  // The other id is told from this one only once a check gave this one's (spec/HEAL.md 7.2 item
  // 8), so until the layout is learned no directory lists it. The open itself may go on before
  // that, once `connect.wait` has passed (`open.4`).
  const learned = (): boolean => s.client.resource('orders', []).learned
  let opened = false
  const writes: PromiseLike<unknown>[] = []
  for (let step = 0; step < 60; step++) {
    if (!opened && learned() && await settled(p)) opened = true
    switch (below(7)) {
      case 0: lists.set(some(DIRS), []); break
      case 1: case 2: {
        const bad = opened ? BAD : BAD.slice(0, 2)
        const n = 1 + below(3)
        lists.set(some(DIRS), Array.from({ length: n }, () => some(below(3) === 0 ? GOOD : bad)))
        break
      }
      case 3: {
        const at = some([...GOOD, ...DIRS])
        if (s.refuse.delete(at)) break
        s.refuse.add(at)
        if (s.linkTo(at) >= 0) s.drop(s.linkTo(at))
        break
      }
      case 4: { const l = s.linkTo(some([...GOOD, ...DIRS])); if (l >= 0) s.drop(l); break }
      case 5: if (opened && writes.length < 4) writes.push((await p).set([keyIn(below(2), writes.length)], step)); break
      default: break
    }
    s.pump()
    answer(true)
    s.tick(10 + below(1000))
  }
  // The trouble ends. One directory lists a good server; the other lists nothing, or no use.
  for (const at of [...GOOD, ...DIRS]) s.refuse.delete(at)
  const good = some(DIRS)
  for (const d of DIRS) lists.set(d, d === good ? [some(GOOD)] : below(2) === 0 ? [] : [some(BAD.slice(0, 2))])
  const early = opened
  const from = s.now
  // The longest wait at each of the two directories, twice: room for the dials between.
  const bound = 4 * LOOK_MOST_MS
  while (!learned() || !(await settled(p))) {
    assert.ok(s.now - from <= bound, `seed ${seed}: no open ${bound} ms after the trouble ended`)
    answer(false)
    s.tick(100)
  }
  const w = (await p).set([keyIn(1, 9)], 'last')
  for (const x of [...writes, w]) {
    while (!(await settled(x))) {
      assert.ok(s.now - from <= 2 * bound, `seed ${seed}: a write not settled ${2 * bound} ms after the trouble ended`)
      answer(false)
      s.tick(100)
    }
  }
  await w
  for (const x of writes) await x.then(() => {}, () => {})
  await settle()
  return early
}

test('whatever two directories, their servers and the links did, once one directory lists a good server the open resolves and a write settles (soft-directory.8 to .10)', async () => {
  let early = 0
  for (let seed = 1; seed <= 200; seed++) if (await run(seed)) early++
  assert.ok(early > 20 && early < 190, `${early} of 200 opens resolved while the trouble lasted`)
})

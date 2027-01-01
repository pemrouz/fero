// What a process may hold (spec/MEMORY.md, checks M1 and M2): a client over the scripted servers,
// in a process whose memory is modelled: its rows, what the app and the rows gone left as garbage,
// and a collection that frees exactly the garbage.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type FeroError } from '../src/error.ts'
import { Guard, type Room, type Whole } from '../src/memory.ts'
import { slotOfText } from '../src/codec/slot.ts'
import { type Any, Script, draws, fails, groupOfSlot, keyIn, opened, settle, settled } from './script.ts'

const MB = 2 ** 20
/** The bytes of a row of text, and that row. */
const ROW = 2 ** 14, text = 'x'.repeat(ROW)
/** Rows' keys, all of one group's slots, so a batch may name any of them. */
const KEYS = Array.from({ length: 70_000 }, (_, i) => `r${i}`).filter((k) => groupOfSlot(slotOfText(k)) === 0)
const K = keyIn(0)
/** `n` rows of `value`, from the key at `from` on. */
const rowsOf = (n: number, value: unknown, from = 0): Record<string, unknown> => Object.fromEntries(KEYS.slice(from, from + n).map((k) => [k, value]))

/** A process whose client holds rows of text: what it uses is modelled, in bytes. */
class Process implements Room {
  /** What it takes of its own, in MB. */
  base = 0
  garbage = 0
  reads = 0
  collected = 0
  /** V8's heap and the most it may be, where a test is about that. */
  heap = 0
  most = Infinity
  readonly names: string[] = []
  readonly s: Script
  #had = 0

  constructor(memory: number | null = 100 * MB) { this.s = new Script({ untyped: { memory: { room: this, most: memory } } }) }

  /** What it uses: its own, the rows its client holds, and garbage, which rows that went since the last look are until a collection. */
  read(): ReturnType<Room['read']> {
    this.reads++
    const live = this.base * MB + this.names.reduce((n, name) => n + this.s.client.reads.held(name).length, 0) * ROW
    this.garbage += Math.max(0, this.#had - live)
    this.#had = live
    return { rss: live + this.garbage, heap: this.heap * MB, most: this.most * MB }
  }

  collect(): void {
    this.read()
    this.garbage = 0
    this.collected++
  }

  async open(name: string, opts: Any = {}): Promise<Any> {
    this.names.push(name)
    return opened(this.s, name, { hosts: ['a', 'b', 'c'], linger: { ms: 0 }, ...opts })
  }

  /** `name` has `n` rows more at its servers, from the key at `from` on. */
  rows(name: string, n: number, from = 0, value: unknown = text): void {
    for (let at = 0; at < n; at += 50) this.s.put(rowsOf(Math.min(50, n - at), value, from + at), name)
    this.s.pump()
  }

  /** A second passes: the guard looks. */
  second(): void { this.s.tick(1000); this.s.pump() }
}

// ---- M1: seeded ----

/** A whole of a modelled process, its rows' bytes counted in MB. */
class Modelled implements Whole {
  mb = 0
  over: (why: FeroError) => void = () => {}
  readonly name: string
  constructor(name: string) { this.name = name }
  weighs(): number { return this.mb * MB }
  grows(): number { return MB }
}

test('M1: after each look a process has room, or its wholes hold too little to matter; none ends that a collection would have saved; the last opened of the heavy ones ends first (memory-guard.1, memory-guard.3, memory-guard.5, memory-guard.6)', () => {
  const LIMIT = 2_000
  const met = { ended: 0, several: 0, saved: 0, spared: 0, light: 0, passed: 0, refused: 0, kept: 0 }
  for (let seed = 1; seed <= 1_000; seed++) {
    const rand = draws(seed)
    let base = 0, garbage = 0, spare = 0, collected = 0, ended: Modelled[] = []
    /** The wholes open, in the order they were opened. */
    let open: Modelled[] = []
    const live = (): number => base + spare + open.reduce((n, w) => n + w.mb, 0)
    const used = (): number => live() + garbage
    // What comes next may need 9 MB: the 8 always kept free, and the 1 of `grows`.
    const share = (mb: number): number => (mb + 9) / LIMIT
    const heap = rand(2) === 0
    const room: Room = { read: () => ({ rss: heap ? 0 : used() * MB, heap: heap ? used() * MB : 0, most: LIMIT * MB }), collect: () => { collected++; garbage = 0 } }
    const g = new Guard(room, heap ? null : LIMIT * MB, {
      after: () => () => {}, changed: () => {}, less: '',
      spare: () => { const had = spare; spare = 0; garbage += had; return had * MB },
    })
    for (let step = 0; step < 40; step++) {
      const at = `seed ${seed} step ${step}`, what = rand(10), one = open[rand(Math.max(1, open.length))]
      if (what < 2 && open.length < 6) {
        const w = new Modelled(`t${step}`)
        w.over = () => { ended.push(w); open = open.filter((x) => x !== w); garbage += w.mb }
        const was = used(), no = g.opens(w)
        if (no === null) open.push(w)
        else {
          assert.ok(share(was) >= 0.95 && share(live()) >= 0.9, `${at}: refused with room`)
          met.refused++
        }
      } else if (what === 2 && one !== undefined) {
        // The app ends it: its rows are spare or go.
        g.ended(one)
        open = open.filter((x) => x !== one)
        if (rand(2) === 0) spare += one.mb
        else garbage += one.mb
      } else if (what < 7 && one !== undefined) one.mb += rand(rand(3) === 0 ? 10 : 500)
      else if (what === 7) garbage += rand(800)
      else if (what === 8) base = rand(400)
      else if (rand(4) === 0) base = rand(2_000)
      const before = { used: used(), live: live(), spare, collected, open: [...open] }
      g.look()
      const held = open.reduce((n, w) => n + w.mb, 0), light = held < 0.05 * LIMIT
      assert.ok(share(used()) < 0.95 || light, `${at}: ${used()} used, ${held} of it the wholes'`)
      // Each one ended was the last opened of those that held half an even share then.
      let left = before.open
      for (const w of ended) {
        const even = left.reduce((n, x) => n + x.mb, 0) / left.length
        assert.equal(w, left.findLast((x) => x.mb >= even / 2), `${at}: the order`)
        left = left.filter((x) => x !== w)
      }
      // With the last one ended still there, and nothing spare, a collection would not have been enough.
      const last = ended.at(-1)
      if (last !== undefined) assert.ok(share(live() + last.mb) >= 0.9, `${at}: ${last.name} ended for nothing`)
      if (share(before.used) < 0.95) assert.equal(collected, before.collected, `${at}: a collection below the line`)
      else if (ended.length === 0) met[collected > before.collected ? 'saved' : 'passed']++
      assert.ok(collected - before.collected <= ended.length + 1, `${at}: a collection too many`)
      met.ended += ended.length
      if (ended.length > 1) met.several++
      if (before.spare > 0 && spare === 0) met.spared++
      if (share(used()) >= 0.95 && open.length > 0) met.light++
      if (open.length > 0) met.kept++
      ended = []
    }
  }
  for (const [k, n] of Object.entries(met)) assert.ok(n >= 20, `${k}: met ${n} times`)
})

// ---- M2: one of each ----

test('M2: a whole is refused as it opens where nothing helps, and no server is asked; an open\'s hold too (memory-guard.2)', async () => {
  const p = new Process(), { s } = p
  const f = await p.open('orders')
  p.rows('orders', 10)
  p.base = 93
  const asked = s.subs.length
  const all = f.data.connect()
  const e = await fails(all.ready)
  assert.deepEqual([e.code, e.outcome, e.resource], ['not-held', 'refused', 'orders'])
  assert.match(e.message, /every row of it does not fit: this process uses 93 MB of its 100 MB, and its next rows may need 8 MB at once/)
  assert.match(e.hint as string, /link only the rows you need, or give memory a larger size/)
  assert.equal(await fails(all.closed), e)
  assert.throws(() => all.value, /ended/)
  s.pump()
  assert.equal(s.subs.length, asked, 'no SUB went')
  assert.equal((await fails(p.open('other', { hold: 'all' }))).code, 'not-held')
  // Garbage is no reason: a collection is enough.
  p.base = 10
  p.garbage = 85 * MB
  const now = f.data.connect()
  s.pump()
  await now.ready
  assert.equal(Object.keys(now.value).length, 10)
})

test('M2: a whole that does not fit in its first picture is never ready; an open with hold: \'all\' rejects', async () => {
  const p = new Process(40 * MB), { s } = p
  const f = await p.open('orders')
  p.rows('orders', 180)
  p.base = 27
  const all = f.data.connect()
  s.pump()
  assert.equal((await fails(all.ready)).code, 'not-held')
  assert.deepEqual(s.client.reads.held('orders'), [])
  p.rows('big', 180)
  assert.equal((await fails(p.open('big', { hold: 'all' }))).code, 'not-held')
  assert.deepEqual(s.client.reads.held('big'), [])
})

test('M2: a whole that outgrows the process ends with each link on it; a row\'s link goes on by itself, the resource stays open, and a whole of a few rows stays', async () => {
  const p = new Process(), { s } = p
  // Its rows go as it ends, not once its linger is over.
  const f = await p.open('orders', { linger: { ms: 30_000 } })
  s.put({ [K]: { n: 1 } })
  p.rows('orders', 100)
  const all = f.data.connect(), seen: Any[] = []
  const called = f.data.connect((v: Any) => { seen.push(Object.keys(v).length) })
  const loop = (async () => { for await (const [v] of f.data.connect()) assert.ok(Object.keys(v).length >= 101) })()
  const row = f.data[K].connect()
  s.pump()
  await all.ready
  await settle()
  assert.deepEqual(seen, [101])
  // Opened last, but its end would give nothing back.
  const few = await p.open('few')
  p.rows('few', 10)
  const small = few.data.connect()
  s.pump()
  await small.ready
  p.base = 60
  const subs = s.subs.length, ends = [all.closed, called.closed]
  p.rows('orders', 2_000, 100)
  const why = await fails(ends[0])
  assert.equal(why.code, 'not-held')
  assert.equal(await fails(ends[1]), why, 'one error for every link')
  assert.equal(await fails(loop), why)
  assert.throws(() => all.value, /ended/)
  assert.deepEqual(s.client.reads.held('orders'), [K])
  assert.deepEqual(s.subs.slice(subs).map((x) => x.sub.selector), [2], 'the row subscribes for itself')
  assert.deepEqual(row.value, { n: 1 })
  const w = f.data[K].set({ n: 2 })
  s.pump()
  await w
  assert.deepEqual(row.value, { n: 2 })
  // Said once to who reads no `closed`: here each end was read.
  assert.deepEqual(s.faults, [])
  // It does not come back by itself, and a new one fits once the rows are fewer.
  for (let i = 0; i < 5; i++) p.second()
  assert.deepEqual(s.client.reads.held('orders'), [K])
  // And what fills the process now is not its to let go of.
  p.base = 99
  const { collected } = p
  p.second()
  assert.equal(Object.keys(small.value).length, 10)
  assert.equal(p.collected, collected)
})

test('M2: V8\'s own limit counts with no memory given, and then alone', async () => {
  const p = new Process(null), { s } = p
  const f = await p.open('orders')
  p.base = 1_000_000
  p.most = 100
  p.heap = 84
  const all = f.data.connect()
  s.pump()
  await all.ready
  p.rows('orders', 400)
  p.heap = 87
  p.second()
  const e = await fails(all.closed)
  assert.equal(e.code, 'not-held')
  assert.match(e.message, /JavaScript heap is at 87 MB of the 100 MB Node gives it/)
  assert.match(e.hint as string, /start Node with a larger --max-old-space-size/)
})

test('M2: a table of rows doubles in one piece: near a power of two a whole needs room for it, and it ends without asking for a large piece itself', async () => {
  const p = new Process(null), { s } = p
  p.most = 100
  p.heap = 84
  const f = await p.open('orders')
  // 30,000 rows: the next double is at 32,768, of 1.8 MB, beside the 8 MB always kept free.
  p.rows('orders', 30_000, 0, { n: 1 })
  const all = f.data.connect()
  s.pump()
  await all.ready
  p.second()
  assert.equal(Object.keys(all.value).length, 30_000)
  // And then at 65,536, of 3.5 MB: past 95 of the 100.
  p.rows('orders', 3_000, 30_000, { n: 1 })
  const { lanes } = s.client.folds
  p.second()
  assert.equal(s.client.folds.lanes - lanes, Math.ceil(33_000 / 1_024), 'its rows go a part at a time')
  const e = await fails(all.closed)
  assert.equal(e.code, 'not-held')
  assert.match(e.message, /heap is at 84 MB of the 100 MB Node gives it, and its next rows may need 12 MB at once/)
})

test('M2: a whole linked again inside its linger is the one opened last; one that only lingers goes first', async () => {
  const p = new Process(), { s } = p
  const handles = [await p.open('a', { linger: { ms: 30_000 } }), await p.open('b', { linger: { ms: 30_000 } })]
  const link = async (f: Any): Promise<Any> => { const l = f.data.connect(); s.pump(); await l.ready; return l }
  const first = await link(handles[0]), second = await link(handles[1])
  p.rows('a', 1_000)
  p.rows('b', 1_000)
  first.disconnect()
  const again = await link(handles[0])
  p.base = 56
  p.second()
  assert.equal((await fails(again.closed)).code, 'not-held')
  assert.equal(Object.keys(second.value).length, 1_000)
  second.disconnect()
  assert.equal(s.client.reads.held('b').length, 1_000, 'it lingers')
  p.base = 80
  p.second()
  assert.deepEqual(s.client.reads.held('b'), [])
})

test('M2: health warns from 80 %, its row the same until what it says changes, and stops below', async () => {
  const p = new Process()
  const f = await p.open('orders')
  const told: Any[] = []
  f.cluster.connect((v: Any) => { told.push(v.health) })
  p.base = 71
  p.second()
  await settle()
  assert.deepEqual(told, [[]])
  p.base = 72
  p.second()
  await settle()
  const [row] = f.cluster.value.health
  assert.deepEqual({ ...row, since: 0 }, { kind: 'memory', severity: 'warn', since: 0, message: 'this process uses 72 MB of its 100 MB, and its next rows may need 8 MB at once', fix: 'End links on whole resources, link only the rows you need, or give memory a larger size.' })
  assert.ok(Math.abs(row.since - Date.now()) < 10_000)
  const v = f.cluster.value
  p.second()
  assert.equal(f.cluster.value, v)
  p.base = 82
  p.second()
  await settle()
  assert.equal(f.cluster.value.health[0].since, row.since, 'since it began')
  assert.match(f.cluster.value.health[0].message, /82 MB/)
  assert.equal(p.collected, 0, 'a warning collects nothing')
  p.base = 50
  p.collect()
  p.second()
  await settle()
  assert.deepEqual(f.cluster.value.health, [])
  assert.equal(told.length, 4)
})

test('M2: no whole and no memory given: it never looks; with a whole, once a second and after each 256 KiB', async () => {
  const p = new Process(null), { s } = p
  const f = await p.open('orders')
  const row = f.data[K].connect()
  s.pump()
  await row.ready
  for (let i = 0; i < 5; i++) p.second()
  s.put({ [K]: 'x'.repeat(2 ** 19) })
  s.pump()
  assert.equal(p.reads, 0)
  const all = f.data.connect()
  s.pump()
  await all.ready
  const began = p.reads
  p.second()
  assert.equal(p.reads - began, 1)
  s.put({ [K]: 'x' })
  s.pump()
  assert.equal(p.reads - began, 1, 'a small change is no reason to look')
  s.put({ [K]: 'x'.repeat(2 ** 18) })
  s.pump()
  assert.equal(p.reads - began, 2)
  all.disconnect()
  const ended = p.reads
  for (let i = 0; i < 5; i++) p.second()
  assert.equal(p.reads, ended)
  assert.equal(await settled(all.closed), true)
})

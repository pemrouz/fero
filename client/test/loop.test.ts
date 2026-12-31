// C5 (spec/READS.md): the state forms. The loop over `connect()` (`connect.4`, pick 9): each turn
// the newest value and the changes since the last turn, merged a row, the first `prev` and the
// last row, an add then a remove leaving none; a turn only for changes, and on a field only for a
// value not `Object.is` the last turn's; the first turn the picture; one loop a handle; `break`
// and every end. Then the state rule's table (`state-rule.1`, pick 11) over a callback,
// `get({ when })` and the loop, for writes at, below, above and beside each lens. A write at or
// below a lens gives it a change; above it, one only where its value changed, a new object
// counting; beside it, none.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { EventEmitter } from 'node:events'
import { spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { type Step } from '../src/codec/change.ts'
import { BAD_CURSOR } from '../src/codec/code.ts'
import { PARTITION } from '../src/codec/flow.ts'
import { FeroError } from '../src/error.ts'
import { switchAllOn, switchOff, offHits } from '../src/rule.ts'
import { Script, opened, rejection, settle, settled, type Any } from './script.ts'
import { J, K, M, go, start, subOf } from './reading.ts'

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

/** A loop over `connect()` on the lens: its turns past the first are counted; its end is `break`'s. */
const LOOP: Form = {
  name: 'loop',
  async on(lens, count) {
    const it = lens.connect()[Symbol.asyncIterator]()
    const first = await it.next()
    assert.equal(first.value[1].first, true, 'the first turn is the picture')
    void (async () => { for (let r = await it.next(); r.done !== true; r = await it.next()) count() })()
    return () => { void it.return() }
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

test('C5 the state rule\'s table over a callback, get({ when }) and a loop: a write at or below a lens gives it a change, above it one where its value changed (a new object counts), beside it none (state-rule.1, .2; get.4; connect.4)', async () => {
  await table(CALLBACK)
  await table(WHEN)
  await table(LOOP)
})

// ---- The loop (`connect.4`, pick 9) ----

const isCode = (e: unknown, code: string): boolean => e instanceof FeroError && e.code === code

/** A turn as the tests compare it: its first flag, and each entry's type, key, prev and row. */
const turnOf = (r: IteratorResult<Any>): unknown => {
  assert.notEqual(r.done, true, 'a turn, not the end')
  const [, c] = r.value
  return { first: c.first, diff: c.diff.map((e: Any) => [e.type, e.key, e.prev ?? null, e.row ?? null]) }
}

test('C5 a loop\'s first turn is the picture, its rows as adds; then a turn a commit, with the commit\'s changes; a turn has no recs() or text() (connect.4)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 }, [J]: { n: 2 } })
  const h = f.data.connect()
  const it = h[Symbol.asyncIterator]()
  assert.equal(it[Symbol.asyncIterator](), it, 'the loop is its own iterator')
  const first = await it.next()
  const [rows, c] = first.value
  assert.equal(c.first, true)
  assert.deepEqual(c.diff.map((e: Any) => [e.type, e.key]).sort(), [['add', J], ['add', K]].sort())
  assert.deepEqual({ ...rows }, { [K]: { n: 1 }, [J]: { n: 2 } }, 'the newest value')
  assert.equal(typeof c.cursor, 'string')
  assert.equal('recs' in c || 'text' in c, false, 'no recs() or text()')
  const next = it.next()
  assert.equal(await settled(next), false, 'no turn with no change')
  s.put({ [K]: { n: 3 } })
  assert.deepEqual(turnOf(await next), { first: false, diff: [['update', K, { n: 1 }, { n: 3 }]] })
  // Two next() at once: the first takes the next turn, the second the one after it.
  const [n1, n2] = [it.next(), it.next()]
  s.put({ [K]: { n: 4 } })
  assert.deepEqual(turnOf(await n1), { first: false, diff: [['update', K, { n: 3 }, { n: 4 }]] })
  assert.equal(await settled(n2), false, 'the second waits for a turn of its own')
  s.put({ [K]: { n: 5 } })
  assert.deepEqual(turnOf(await n2), { first: false, diff: [['update', K, { n: 4 }, { n: 5 }]] })
  // A row's loop: its row, and its version on the turn as a callback's c.version is.
  const r = f.data[K].connect()[Symbol.asyncIterator]()
  const rf = await r.next()
  assert.deepEqual(rf.value[0], { n: 5 })
  s.put({ [K]: { n: 6 } })
  const t = await r.next()
  assert.deepEqual(t.value[0], { n: 6 })
  assert.equal(t.value[1].version, t.value[1].diff[0].version)
  void it.return()
  void r.return()
})

test('C5 a slow loop skips to the newest: what came between two turns is one turn, merged a row, the first prev and the last row; an add then a remove leaves no entry; one entry a changed row (connect.4)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 }, [J]: { n: 1 } })
  const it = f.data.connect()[Symbol.asyncIterator]()
  await it.next()
  // Not read while 100 commits come: K updated 50 times, J removed, M added then removed.
  for (let i = 2; i <= 51; i++) s.put({ [K]: { n: i } })
  s.put({ [J]: undefined })
  s.put({ [M]: { n: 9 } })
  s.put({ [M]: undefined })
  await settle()
  const t = await it.next()
  assert.deepEqual(turnOf(t), { first: false, diff: [['update', K, { n: 1 }, { n: 51 }], ['remove', J, { n: 1 }, null]] })
  assert.deepEqual({ ...t.value[0] }, { [K]: { n: 51 } }, 'the newest value')
  // A remove then an add again is an update, its prev the row before the remove.
  s.put({ [K]: undefined })
  s.put({ [K]: { n: 60 } })
  await settle()
  assert.deepEqual(turnOf(await it.next()), { first: false, diff: [['update', K, { n: 51 }, { n: 60 }]] })
  // Only an add then a remove between two turns: no turn.
  s.put({ [M]: { n: 1 } })
  s.put({ [M]: undefined })
  await settle()
  const none = it.next()
  assert.equal(await settled(none), false, 'an empty merge gives no turn')
  s.put({ [J]: { n: 7 } })
  assert.deepEqual(turnOf(await none), { first: false, diff: [['add', J, null, { n: 7 }]] })
  // What came before the first turn is merged into it: the picture's adds, at their last rows.
  const g = f.data.connect()[Symbol.asyncIterator]()
  s.put({ [K]: { n: 61 } })
  s.put({ [M]: { n: 2 } })
  s.put({ [J]: undefined })
  await settle()
  const gf = turnOf(await g.next()) as Any
  assert.equal(gf.first, true)
  assert.deepEqual(gf.diff.sort(), [['add', K, null, { n: 61 }], ['add', M, null, { n: 2 }]])
  void it.return()
  void g.return()
})

test('C5 a merged turn is the last commit\'s: its time, its version and its cursor, and each merged entry has its last version, as a callback is handed them (connect.4)', async () => {
  for (const on of ['row', 'root'] as const) {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const lens = (): Any => (on === 'row' ? f.data[K] : f.data)
    const commits: Any[] = []
    const cb = lens().connect((_v: unknown, c: Any) => { commits.push(c) })
    await cb.ready
    const it = lens().connect()[Symbol.asyncIterator]()
    await it.next()
    // Three commits, apart in time, before the loop reads.
    for (let i = 2; i <= 4; i++) {
      s.tick(10)
      s.put({ [K]: { n: i } })
    }
    await settle()
    const [, c] = (await it.next()).value
    const [first, last] = [commits.at(-3), commits.at(-1)]
    assert.notEqual(first.time, last.time, `${on}: the commits are apart in time`)
    assert.notEqual(first.cursor, last.cursor, `${on}: and in place`)
    assert.deepEqual([c.time, c.version, c.cursor], [last.time, last.version, last.cursor], `${on}: the turn's time, version and cursor are the last commit's`)
    if (on === 'row') assert.equal(c.version, last.diff[0].version, 'row: its version is its row\'s')
    assert.deepEqual(c.diff.map((e: Any) => [e.type, e.key, e.prev, e.row, e.version]), [['update', K, { n: 1 }, { n: 4 }, last.diff[0].version]], `${on}: merged, the first prev and the last row at its last version`)
    assert.equal(typeof c.diff[0].version, 'string', `${on}: a version`)
    void it.return()
    cb.disconnect()
  }
})

test('C5 a field\'s loop: a turn only where the field\'s value is another than the last turn\'s; a write beside it gives none (connect.4; state-rule.1)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1, o: 1 } })
  const it = f.data[K].n.connect()[Symbol.asyncIterator]()
  assert.equal((await it.next()).value[0], 1)
  const next = it.next()
  s.commit([{ type: 'update', rows: [K], path: ['o'], at: null, value: 2 }])
  await settle()
  assert.equal(await settled(next), false, 'beside the lens: no turn')
  s.commit([{ type: 'update', rows: [K], path: ['n'], at: null, value: 5 }])
  const t = await next
  assert.equal(t.value[0], 5)
  assert.deepEqual(t.value[1].diff.map((e: Any) => [e.prev, e.row]), [[{ n: 1, o: 2 }, { n: 5, o: 2 }]], 'the changes the callback is called for')
  // 5, then 6, then 5 again before the loop reads: the same value as the last turn, no turn.
  s.commit([{ type: 'update', rows: [K], path: ['n'], at: null, value: 6 }])
  s.commit([{ type: 'update', rows: [K], path: ['n'], at: null, value: 5 }])
  await settle()
  const again = it.next()
  assert.equal(await settled(again), false, 'the value of the last turn: no turn')
  s.commit([{ type: 'update', rows: [K], path: ['n'], at: null, value: 7 }])
  const u = await again
  assert.equal(u.value[0], 7)
  assert.deepEqual(u.value[1].diff.map((e: Any) => [e.prev.n, e.row.n]), [[5, 7]], 'merged since the last turn: its first prev')
  void it.return()
})

test('C5 one loop a handle: a second loop, and a loop over a handle made with a callback, are bad-path; break ends the link (connect.4)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const h = f.data[K].connect()
  h[Symbol.asyncIterator]()
  assert.throws(() => h[Symbol.asyncIterator](), (e: unknown) => isCode(e, 'bad-path') && /second loop/.test((e as FeroError).message))
  const g = f.data[K].connect(() => {})
  assert.throws(() => g[Symbol.asyncIterator](), (e: unknown) => isCode(e, 'bad-path') && /callback/.test((e as FeroError).message))
  h.disconnect()
  g.disconnect()
  // break: the link ends by the app, its selection with its last link.
  const b = f.data[K].connect()
  let turns = 0
  for await (const [v] of b) {
    turns++
    assert.deepEqual(v, { n: 1 })
    break
  }
  assert.equal(turns, 1)
  assert.equal(await b.closed, undefined, 'closed resolves: an end by the app')
  await settle()
  assert.equal(s.client.reads.live, 0, 'the selection ended with its last link')
  // A throw in the loop's body ends it the same way.
  const t = f.data[K].connect()
  await assert.rejects((async () => { for await (const _ of t) throw new Error('mine') })(), /mine/)
  assert.equal(await t.closed, undefined)
  // A loop over a link that has had its first picture: its first turn is the picture now.
  const late = f.data[K].connect()
  await late.ready
  s.put({ [K]: { n: 2 } })
  await settle()
  const lt = await late[Symbol.asyncIterator]().next()
  assert.deepEqual([lt.value[0], lt.value[1].first, lt.value[1].diff.map((e: Any) => [e.type, e.row])], [{ n: 2 }, true, [['add', { n: 2 }]]])
  late.disconnect()
})

test('C5 a loop ends at each end by the app; an end for a reason rejects its next turn with closed\'s error, and a name into an array its first turn (connect.4; lens.6)', async () => {
  for (const by of ['disconnect', 'signal', 'until', 'close', 'return'] as const) {
    for (const waiting of [true, false]) {
      const { s, f } = await start()
      s.put({ [K]: { n: 1 } })
      const ac = new AbortController()
      const sock = Object.assign(new EventEmitter(), { destroyed: false })
      const h = f.data[K].connect({ signal: ac.signal, until: sock })
      const it = h[Symbol.asyncIterator]()
      await it.next()
      const next = waiting ? it.next() : null
      if (by === 'disconnect') h.disconnect()
      else if (by === 'signal') ac.abort()
      else if (by === 'until') { sock.destroyed = true; sock.emit('close') }
      else if (by === 'close') await f.close()
      else assert.deepEqual(await it.return(), { done: true, value: undefined })
      const what = `${by}, ${waiting ? 'a turn waited for' : 'no turn waited for'}`
      assert.deepEqual(await (next ?? it.next()), { done: true, value: undefined }, what)
      assert.deepEqual(await it.next(), { done: true, value: undefined }, `${what}: and after`)
      assert.equal(await h.closed, undefined, what)
      assert.equal(s.faults.length, 0, what)
    }
  }
  // An END code: the next turn rejects with it, a waiting one or the next asked; then the loop is done; no line.
  for (const waiting of [true, false]) {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const it = f.data[K].connect()[Symbol.asyncIterator]()
    await it.next()
    const next = waiting ? it.next() : null
    s.put({ [K]: { n: 2 } })
    const ss = subOf(s, PARTITION, K)
    s.end(ss.link, { sub: ss.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    if (!waiting) await settle()
    assert.ok(isCode(await rejection(next ?? it.next()), 'bad-cursor'), `waiting: ${waiting}`)
    assert.deepEqual(await it.next(), { done: true, value: undefined })
    assert.equal(s.faults.length, 0, 'the loop read the reason: no line')
  }
  // A name into an array: its first turn rejects bad-path; a later commit that makes it so, its next.
  {
    const { s, f } = await start()
    s.put({ [K]: { items: [1] } })
    const it = f.data[K].items.length.connect()[Symbol.asyncIterator]()
    assert.ok(isCode(await rejection(it.next()), 'bad-path'))
    s.put({ [J]: { a: { b: 1 } } })
    const jt = f.data[J].a.b.connect()[Symbol.asyncIterator]()
    await jt.next()
    s.put({ [J]: { a: [1] } })
    await settle()
    assert.ok(isCode(await rejection(jt.next()), 'bad-path'))
    assert.equal(s.faults.length, 0)
  }
  // A loop made after its link ended: at once done, or the reason.
  {
    const { f } = await start()
    const h = f.data[K].connect()
    h.disconnect()
    assert.deepEqual(await h[Symbol.asyncIterator]().next(), { done: true, value: undefined })
  }
  {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const h = f.data[K].connect()
    await h.ready
    void h.closed
    const ss = subOf(s, PARTITION, K)
    s.end(ss.link, { sub: ss.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    const it = h[Symbol.asyncIterator]()
    assert.ok(isCode(await rejection(it.next()), 'bad-cursor'), 'a loop made after an end for a reason: its first turn rejects with it')
    assert.deepEqual(await it.next(), { done: true, value: undefined }, 'then it is done')
  }
})

// READS.md's bounds: a loop holds one merged entry a changed row. Read in a fresh process, run
// with --expose-gc, whose heap holds nothing else.
test('C5 a slow loop holds one merged entry a changed row: the rows of the commits between its first prev and its last entry are let go (connect.4)', () => {
  const probe = fileURLToPath(new URL('./loop-bound.ts', import.meta.url))
  const run = spawnSync(process.execPath, ['--expose-gc', '--experimental-strip-types', '--no-warnings', probe], { encoding: 'utf8' })
  assert.equal(run.status, 0, run.stderr)
  const [held, between] = run.stdout.trim().split(' ').map(Number)
  assert.equal(between, 198, 'the rows between')
  assert.equal(held, 0, `the loop holds ${held} of the ${between} rows between`)
})

// Last in the file: a test that switches a rule off resets every rule after it.
test('C5 the state rule\'s marker bites: off, every commit counts, a write beside a lens too (state-rule.1)', async () => {
  try {
    switchOff('state-rule.1')
    // The first write is at n and beside m and m.x: off, m and m.x are given it.
    for (const form of [CALLBACK, WHEN, LOOP]) {
      await assert.rejects(table(form), (e: Error) => e.message.startsWith(`${form.name}, at n\n`) && /\+ {3}'m\.x'/.test(e.message))
    }
    assert.ok(offHits() > 0, 'the marker was reached')
  } finally { switchAllOn() }
})

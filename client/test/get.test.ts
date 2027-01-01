// `get()` against the scripted server (client DESIGN 2.9; CL6): from the store or by one trip, the
// root's, a version beside the value (spec/SURFACE.md 5.5), the positions it carries, and its
// refusals. Each test goes red on the mistake it names.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { rowsObject } from '../src/get.ts'
import { AGAIN_MS, Timers } from '../src/net.ts'
import { BAD_CURSOR, EXPIRED, MOVED, RETRY, VIEW_TOO_BIG } from '../src/codec/code.ts'
import { CAP } from '../src/codec/frame.ts'
import { FeroError } from '../src/error.ts'
import { offHits, switchAllOn, switchOff } from '../src/rule.ts'
import { Writer } from '../src/codec/num.ts'
import { ONE_READ, PARTITION, STATE } from '../src/codec/flow.ts'
import { type Answer, NO_LEADER_HINT } from '../src/codec/answer.ts'
import { versionText } from '../src/codec/version.ts'
import { cursorText } from '../src/positions.ts'
import { type ServerSub, Script, EPOCH_MS, layout, frameOf, groupOfSlot, keyIn, settle, settled } from './script.ts'
import { K, J, M, X, slot, start, go, whole, subOf, seqIn, change, deltaOn } from './reading.ts'
import { putSnap } from './server-half.ts'

test('the object of every row: each key an own property, `__proto__` among them; frozen with each row, a key put twice its last row', () => {
  const v = rowsObject((put) => { put('a', { n: 1 }); put('__proto__', { n: 2 }); put('a', { n: 3 }); put('toString', 4) })
  assert.deepEqual(Object.entries(v), [['a', { n: 3 }], ['__proto__', { n: 2 }], ['toString', 4]])
  assert.equal(Object.getPrototypeOf(v), Object.prototype)
  assert.equal((v as { n?: unknown }).n, undefined, 'no row is the object\'s prototype')
  for (const d of Object.values(Object.getOwnPropertyDescriptors(v))) assert.deepEqual([d.writable, d.configurable, Object.isFrozen(d.value)], [false, false, true])
})

// ---- A row ----

test('get on a row not held: one SUB of selector 3 with its slot\'s floor; its picture\'s row, frozen; nothing kept; END end settles it (get.1, positions.2, subscribe.28)', async () => {
  const { s, f } = await start()
  const ack = await f.set([K], { n: 1, deep: { x: 1 } })
  assert.equal(ack.version, versionText(0, 1))
  const v = await f.data[K].get()
  assert.deepEqual(v, { n: 1, deep: { x: 1 } })
  assert.ok(Object.isFrozen(v) && Object.isFrozen(v.deep), 'frozen deeply')
  const r = subOf(s, ONE_READ, K)
  assert.deepEqual([r.sub.mode, r.sub.group], [STATE, groupOfSlot(slot(K))])
  assert.deepEqual(r.sub.cursor, [{ slot: slot(K), at: { epoch: 0, seq: 1 } }], 'its floor: the highest position seen')
  assert.deepEqual(s.client.reads.held('orders'), [], 'nothing kept')
  assert.equal(s.client.reads.live, 0, 'settled')
  assert.equal(await f.data[K].deep.x.get(), 1)
  assert.equal(await f.data[J].get(), undefined, 'no row')
  assert.deepEqual(subOf(s, ONE_READ, J).sub.cursor, [], 'a slot never seen: no floor')
  assert.equal(s.faults.length, 0)
})

test('get on a held row answers from the store with no trip (get.2; CL6)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  const before = s.subs.length
  assert.deepEqual(await f.data[K].get(), { n: 1 })
  assert.equal(await f.data[K].n.get(), 1)
  assert.equal(await f.data[J].get(), undefined)
  assert.equal(s.subs.length, before, 'no trip')
  const t = await start()
  t.s.put({ [K]: { n: 1 } })
  const p = t.f.data[K].connect()
  await p.ready
  const n = t.s.subs.length
  assert.equal(await t.f.data[K].n.get(), 1)
  assert.equal(t.s.subs.length, n, 'a ready partition holds it too')
})

test('get() on a partition whose own SUB stopped makes a trip: a stopped subscription holds nothing', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const p = f.data[K].connect()
  await p.ready
  const ps = subOf(s, PARTITION, K)
  s.end(ps.link, { sub: ps.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(s)
  s.put({ [K]: { n: 2 } })
  await settle()
  const before = s.subs.length
  assert.deepEqual(await f.data[K].get(), { n: 2 }, 'the server\'s row, not the stopped one')
  assert.equal(s.subs.length, before + 1, 'a trip')
  assert.equal(subOf(s, ONE_READ, K).sub.selector, ONE_READ)
})

test('a one-time read goes again after 200 ms on retry or a lost link, and is refused with the code of any other END', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.auto.subs = false
  const g = f.data[K].get()
  await settle()
  const r = subOf(s, ONE_READ, K)
  s.end(r.link, { sub: r.sub.sub, code: RETRY, where: null, earliest: null })
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  const r2 = subOf(s, ONE_READ, K)
  assert.notEqual(r2, r)
  s.answer(r2)
  await go(s)
  assert.deepEqual(await g, { n: 1 })
  const h = f.data[J].get()
  await settle()
  const r3 = subOf(s, ONE_READ, J)
  s.end(r3.link, { sub: r3.sub.sub, code: VIEW_TOO_BIG, where: null, earliest: null })
  await go(s)
  const e = await Promise.resolve(h).then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError && e.code === 'view-too-big' && e.outcome === 'refused', String(e))
})

// ---- The root ----

test('get on the root: with the whole ready, a plain object of its rows, frozen; else not-held', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const e = await Promise.resolve(f.data.get()).then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError && e.code === 'not-held', String(e))
  const w = f.data.connect()
  await w.ready
  const all = await f.data.get()
  assert.deepEqual(all, { [K]: { n: 1 } })
  assert.ok(Object.isFrozen(all[K]))
})

test('get() on the root gives a frozen object: no row can be added, removed or put in its place', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  const all = await f.data.get()
  assert.ok(Object.isFrozen(all), 'the object itself, not only its rows')
  assert.throws(() => { all[J] = 1 }, TypeError)
  assert.throws(() => { delete all[K] }, TypeError)
  assert.ok(Object.isFrozen(all[K]))
})

test('get({ version: true }) on the root: every row, with its place in its groups\' logs beside them, the text a commit\'s c.cursor gives and changes({ from }) takes; from a root read that waits too (get.3; spec/LOG.md, "A whole resource\'s place")', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const texts: string[] = []
  const w = f.data.connect((_v: unknown, c: { cursor: string }) => { texts.push(c.cursor) })
  await w.ready
  const id = s.idOf('orders')
  const at = await f.data.get({ version: true })
  assert.deepEqual(at, { value: { [K]: { n: 1 } }, version: cursorText(id, 1, [{ group: 0, epoch: 0, index: 1, count: 0 }, { group: 1, epoch: 0, index: 0, count: 0 }]) })
  assert.ok(Object.isFrozen(at) && Object.isFrozen(at.value))
  assert.deepEqual(texts, [at.version])
  const r = f.data.changes({ from: at.version })
  assert.equal(r.cursor, at.version)
  r.disconnect()
  // One that waits for this process's own write answers with the place that holds it.
  s.auto.deltas = false
  f.set([K], { n: 2 })
  await settle()
  const late = f.data.get({ version: true })
  assert.equal(await settled(late), false)
  s.deltaOf(whole(s, 0), [s.book().batches.at(-1)!])
  await go(s)
  assert.deepEqual(await late, { value: { [K]: { n: 2 } }, version: texts[1] })
  assert.equal(texts[1], cursorText(id, 1, [{ group: 0, epoch: 0, index: 2, count: 0 }, { group: 1, epoch: 0, index: 0, count: 0 }]))
})

test('get() on the root once a stop ended the whole is refused not-held, a FeroError, at once or while it waits (connect.8)', async () => {
  const notHeld = (e: unknown): boolean => e instanceof FeroError && e.code === 'not-held' && e.outcome === 'refused'
  // The group stops: the whole's links end with its code, and the whole with them.
  {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const w = f.data.connect()
    await w.ready
    const w0 = whole(s, 0)
    s.end(w0.link, { sub: w0.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    await assert.rejects(w.closed, (e: unknown) => e instanceof FeroError && e.code === 'bad-cursor')
    const all = f.data.get()
    assert.equal(await settled(all), true, 'at once')
    await assert.rejects(Promise.resolve(all), notHeld)
  }
  // A root get waits for the floor; then the group stops.
  {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const w = f.data.connect()
    await w.ready
    s.auto.deltas = false
    await settle()
    f.set([K], { n: 2 })
    await settle()
    const all = f.data.get()
    assert.equal(await settled(all), false, 'it waits for the whole to reach the floor')
    const w0 = whole(s, 0)
    s.end(w0.link, { sub: w0.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    assert.equal(await settled(all), true, 'the stop refuses it')
    await assert.rejects(Promise.resolve(all), notHeld)
  }
})

// ---- With its version (spec/SURFACE.md 5.5, tests C1 to C3; get.3) ----

test('C1: get({ version: true }) on a held row answers { value, version } from the store, the write\'s ack.version, with no trip; a removed row answers undefined (get.3)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 }, [J]: { n: 2 } })
  const w = f.data.connect()
  await w.ready
  const ack = await f.set([K], { n: 3, deep: { x: 1 } })
  assert.equal(ack.version, versionText(0, 2))
  const before = s.subs.length
  const trips = s.client.folds.heldTrips
  const v = await f.data[K].get({ version: true })
  assert.deepEqual(v, { value: { n: 3, deep: { x: 1 } }, version: ack.version })
  assert.ok(Object.isFrozen(v) && Object.isFrozen(v.value), 'frozen, as get() gives a row')
  assert.deepEqual(await f.data[K].deep.x.get({ version: true }), { value: 1, version: ack.version }, 'a field: the row\'s version')
  assert.deepEqual(await f.data[K].gone.get({ version: true }), { value: undefined, version: ack.version }, 'a missing field: the row is there')
  assert.deepEqual(await f.data[K].get(), { n: 3, deep: { x: 1 } }, 'with no argument, the value alone')
  const gone = await f.remove([J])
  assert.equal(typeof gone.version, 'string')
  assert.equal(await f.data[J].get({ version: true }), undefined, 'a removed row')
  assert.equal(await f.data[M].get({ version: true }), undefined, 'a row never written')
  assert.equal(s.subs.length, before, 'no trip')
  assert.equal(s.client.folds.heldTrips, trips, 'CL6')
  // A partition's own selection holds its row too.
  const t = await start()
  t.s.epoch = 2
  t.s.put({ [K]: { n: 1 } })
  const p = t.f.data[K].connect()
  await p.ready
  const n = t.s.subs.length
  assert.deepEqual(await t.f.data[K].get({ version: true }), { value: { n: 1 }, version: versionText(2, 1) })
  assert.equal(t.s.subs.length, n, 'no trip')
  assert.equal(s.faults.length + t.s.faults.length, 0)
})

test('C2: get({ version: true }) on a row not held: one SUB of selector 3, and the picture row\'s version as text; no row, undefined; nothing kept (get.3, get.1)', async () => {
  const { s, f } = await start()
  s.epoch = 1
  s.put({ [K]: { n: 1, deep: { x: 1 } } })
  s.epoch = 3
  s.put({ [K]: { n: 2, deep: { x: 2 } } })
  const v = await f.data[K].get({ version: true })
  assert.deepEqual(v, { value: { n: 2, deep: { x: 2 } }, version: versionText(3, 2) })
  assert.ok(Object.isFrozen(v) && Object.isFrozen(v.value.deep), 'frozen deeply')
  const r = subOf(s, ONE_READ, K)
  assert.deepEqual([r.sub.mode, r.sub.group], [STATE, groupOfSlot(slot(K))])
  assert.deepEqual(await f.data[K].deep.x.get({ version: true }), { value: 2, version: versionText(3, 2) })
  assert.deepEqual(await f.data[K].none.get({ version: true }), { value: undefined, version: versionText(3, 2) })
  const reads = s.subs.filter((x) => x.sub.selector === ONE_READ).length
  assert.equal(reads, 3, 'one SUB a read')
  assert.equal(await f.data[J].get({ version: true }), undefined, 'no row')
  s.put({ [J]: { n: 1 } })
  s.put({ [J]: undefined })
  assert.equal(await f.data[J].get({ version: true }), undefined, 'a removed row')
  assert.deepEqual(s.client.reads.held('orders'), [], 'nothing kept')
  assert.equal(s.client.reads.live, 0, 'settled')
  assert.equal(s.faults.length, 0)
})

// ---- Its options (spec/READS.md picks 7 and 8, test C2; get.4) ----

/** The error a promise rejects with; it fails the test where the promise resolves. */
const rejection = async (p: unknown): Promise<FeroError> => {
  const e = await Promise.resolve(p).then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError, String(e))
  return e
}

test('C2 the option reader: a plain object of version, fresh, when, signal and timeout, each of its one form; anything else is bad-arg where called, and nothing is sent (spec/READS.md pick 7)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  const subs = s.subs.length
  const drains = s.drains.length
  const fn = (): boolean => true
  const signal = new AbortController().signal
  const getter = Object.defineProperty({}, 'version', { get: () => true, enumerable: true })
  // Not a plain object, or a version hidden: each looks like { version: true } and is not it.
  const inherits = Object.create({ fresh: true }, { version: { value: true, enumerable: true } })
  const hidden = Object.defineProperty({}, 'version', { value: true })
  const made = new (class Opts { version = true })()
  const odd: [unknown[], RegExp][] = [
    [[{ when: 'x' }], /when/], [[{ when: f.data[K] }], /when/], [[{ version: false }], /version/], [[{ version: 1 }], /version/],
    [[{ version: 'true' }], /version/], [[{ fresh: false }], /fresh/], [[{ signal: {} }], /signal/], [[{ signal: true }], /signal/],
    [[{ timeout: -1 }], /timeout/], [[{ timeout: 0 }], /timeout/], [[{ timeout: 'soon' }], /timeout/], [[{ timeout: NaN }], /timeout/],
    [[{ when: fn, version: true }], /when/], [[{ when: fn, fresh: true }], /when/], [[{ at: 1 }], /takes/], [[{ x: 1 }], /takes/],
    [[{ version: true }, 2], /one options object/], [[getter], /takes/], [[{ version: true, [Symbol('s')]: 1 }], /takes/], [[[true]], /one options object/],
    [[true], /one options object/], [[5], /one options object/], [[inherits], /one options object/], [[hidden], /takes/], [[made], /one options object/],
  ]
  for (const [args, hint] of odd) {
    const e = await rejection(f.data[K].get(...args))
    assert.equal(e.code, 'bad-arg', String(args))
    assert.match(e.hint, hint, `${String(args)}: ${e.hint}`)
  }
  // The root is no one row to ask fresh (pick 6).
  const fresh = await rejection(f.data.get({ fresh: true }))
  assert.equal(fresh.code, 'bad-arg')
  assert.match(fresh.hint, /a row's lens, get\(\{ fresh: true \}\)/)
  assert.equal(s.subs.length, subs, 'no SUB')
  assert.equal(s.drains.length, drains, 'nothing sent')
  // Each option's one form is taken.
  assert.deepEqual(await f.data[K].get(undefined), { n: 1 }, 'undefined is no argument, as before')
  const bare = Object.assign(Object.create(null), { version: true })
  assert.equal((await f.data[K].get(bare)).version, versionText(0, 1), 'a plain object with no prototype')
  assert.deepEqual(await f.data[K].get({ signal, timeout: '5s' }), { n: 1 })
  assert.deepEqual(await f.data[K].get({ timeout: 10 }), { n: 1 })
  assert.equal((await f.data[K].get({ version: true, signal, timeout: '1m' })).version, versionText(0, 1))
  assert.deepEqual(await f.data[K].get({ when: fn, signal, timeout: 50 }), { n: 1 })
  assert.deepEqual(await f.data.get({ signal }), { [K]: { n: 1 } })
  assert.deepEqual(await f.data.get({ when: fn }), { [K]: { n: 1 } })
  assert.deepEqual(s.faults, [])
})

test('C2 get({ fresh: true }) asks its group\'s leader by one flagged SUB, a held row\'s too, never the store; with version, both (get.3; spec/READS.md pick 6)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [X]: { n: 2 } })
  const all = f.data.connect()
  await all.ready
  for (const [key, leader, n] of [[K, 'a', 1], [X, 'b', 2]] as const) {
    const before = s.subs.length
    assert.deepEqual(await f.data[key].get({ fresh: true, version: true }), { value: { n }, version: versionText(0, 1) })
    assert.equal(s.subs.length, before + 1, 'one trip, though the row is held')
    const r = subOf(s, ONE_READ, key)
    assert.deepEqual([r.address, r.sub.fresh], [leader, true], 'to the leader, asked fresh')
  }
  assert.equal(await f.data[K].n.get({ fresh: true }), 1)
  assert.equal(s.client.folds.heldTrips, 0, 'no trip was one too many')
  all.disconnect()
  await settle()
  assert.deepEqual(await f.data[K].get(), { n: 1 })
  assert.equal(subOf(s, ONE_READ, K).sub.fresh, undefined, 'a plain read asks nothing fresh')
  assert.deepEqual(s.faults, [])
})

test('C2 a fresh read follows moved, and leaves a leader that ended it retry or whose link is lost; the reads after it go where it learned (spec/READS.md picks 3, 6)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 }, [J]: { n: 2 }, [M]: { n: 3 } })
  s.auto.subs = false
  // From here no check's answer says who leads group 0: what the reads learn is what they are told.
  s.check = layout(NO_LEADER_HINT)
  // Asks `key` fresh, and lets go of the SUB before it: gives the SUB that went.
  const asked = async (key: string): Promise<ServerSub> => {
    void f.data[key].get({ fresh: true })
    await settle()
    return subOf(s, ONE_READ, key)
  }
  // Ends `r` with `code`, and gives where its read goes next.
  const next = async (r: ServerSub, code: number, where: string | null): Promise<ServerSub> => {
    s.end(r.link, { sub: r.sub.sub, code, where, earliest: null })
    await go(s)
    s.tick(AGAIN_MS)
    await settle()
    const n = subOf(s, ONE_READ, r.sub.key?.[0] as string)
    assert.notEqual(n, r, 'it went again')
    assert.equal(n.sub.fresh, true, 'asked fresh again')
    return n
  }
  const k = await asked(K)
  assert.equal(k.address, 'a')
  const k2 = await next(k, MOVED, 'c')
  assert.equal(k2.address, 'c', 'where moved named')
  const j = await asked(J)
  assert.equal(j.address, 'c', 'the next read goes to the leader learned')
  assert.notEqual((await next(j, RETRY, null)).address, 'c', 'not the one that ended it')
  const m = await asked(M)
  assert.notEqual(m.address, 'c', 'nor does the read after it')
  s.drop(m.link)
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  const m2 = subOf(s, ONE_READ, M)
  assert.ok(m2 !== m && m2.address !== m.address && m2.sub.fresh === true, 'a lost link sends it elsewhere')
})

test('C2 a signal that has aborted rejects aborted at the call, and nothing is sent: a row not held, the root, a when (spec/READS.md pick 7)', async () => {
  const { s, f } = await start()
  const ac = new AbortController()
  ac.abort()
  const subs = s.subs.length
  for (const p of [f.data[K].get({ signal: ac.signal }), f.data[K].n.get({ signal: ac.signal, version: true }), f.data.get({ signal: ac.signal }), f.data[K].get({ when: () => true, signal: ac.signal })]) {
    const e = await rejection(p)
    assert.equal(e.code, 'aborted')
    assert.match(e.message, /signal/)
  }
  await settle()
  assert.equal(s.subs.length, subs, 'no SUB')
})

test('C2 a one-time read that waits ends at its signal or its timeout, aborted, and its SUB ends; a root read that waits too; the client asks a tick at the timeout (spec/READS.md pick 7)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.auto.subs = false
  const ac = new AbortController()
  const a = f.data[K].get({ signal: ac.signal })
  await settle()
  const sa = subOf(s, ONE_READ, K)
  ac.abort()
  const ea = await rejection(a)
  assert.equal(ea.code, 'aborted')
  assert.deepEqual(ea.key, [K])
  await settle()
  assert.ok(s.ends.some((e) => e.link === sa.link && e.end.sub === sa.sub.sub), 'its SUB ended')
  const t0 = s.now
  const b = f.data[K].n.get({ timeout: '2s' })
  await settle()
  const sb = s.subs.at(-1) as ServerSub
  assert.equal(s.client.due(), t0 + 2000, 'a tick asked at the timeout')
  s.tick(1999)
  assert.equal(await settled(b), false, 'not before')
  s.tick(1)
  const eb = await rejection(b)
  assert.equal(eb.code, 'aborted')
  assert.match(eb.message, /2000 ms/)
  await settle()
  assert.ok(s.ends.some((e) => e.link === sb.link && e.end.sub === sb.sub.sub), 'its SUB ended')
  assert.equal(s.client.due() === t0 + 2000, false, 'its tick is dropped')
  // An answer after the end changes nothing; a later get goes on as before.
  s.answer(sb)
  await settle()
  s.auto.subs = true
  assert.equal(await f.data[K].n.get({ timeout: 50 }), 1)
  // The root, waiting for the whole to reach this process's floor.
  const { s: r, f: g } = await start()
  r.put({ [K]: { n: 1 } })
  const all = g.data.connect()
  await all.ready
  r.auto.deltas = false
  // Its ack raises the floor; the whole's DELTA does not come, so the write and the read wait.
  void g.set([K, 'n'], 2)
  await settle()
  const c = g.data.get({ timeout: 100 })
  const d = new AbortController()
  const e2 = g.data.get({ signal: d.signal })
  await settle()
  assert.equal(await settled(c), false, 'it waits for the floor')
  d.abort()
  assert.equal((await rejection(e2)).code, 'aborted')
  r.tick(100)
  assert.equal((await rejection(c)).code, 'aborted')
  assert.deepEqual(s.faults, [])
})

test('C2 a wait lets go of its signal\'s listener and its timeout at its end: at its answer, and at its signal with a timeout set (spec/READS.md pick 7)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 }, [J]: { n: 5 } })
  // An AbortSignal by its shape, which counts its listeners.
  const fns = new Set<() => void>()
  const sig = {
    aborted: false,
    addEventListener: (_ev: string, fn: () => void) => { fns.add(fn) },
    removeEventListener: (_ev: string, fn: () => void) => { fns.delete(fn) },
    abort() { this.aborted = true; for (const fn of [...fns]) fn() },
  }
  // Answered: a when, and a one-time read of a row not held.
  const p = f.data[K].n.get({ when: (v: unknown) => v === 2, signal: sig, timeout: '1m' })
  await settle()
  assert.equal(fns.size, 1, 'it waits: its listener')
  const t0 = s.now
  s.quiet()
  assert.equal(s.client.due(), t0 + 60_000, 'it waits: its timeout')
  await f.set([K, 'n'], 2)
  assert.equal(await p, 2)
  assert.equal(fns.size, 0, 'answered: its listener dropped')
  assert.equal(s.client.due() === t0 + 60_000, false, 'answered: its timeout dropped')
  assert.deepEqual(await f.data[J].get({ signal: sig, timeout: '3m' }), { n: 5 })
  assert.equal(fns.size, 0, 'a one-time read answered: its listener dropped')
  assert.equal(s.client.due() === s.now + 180_000, false, 'a one-time read answered: its timeout dropped')
  // Ended by its signal: its timeout goes too.
  const t1 = s.now
  const q = f.data[K].n.get({ when: () => false, signal: sig, timeout: '2m' })
  await settle()
  s.quiet()
  assert.equal(s.client.due(), t1 + 120_000)
  sig.abort()
  assert.equal((await rejection(q)).code, 'aborted')
  assert.equal(s.client.due() === t1 + 120_000, false, 'ended by its signal: its timeout dropped')
  assert.equal(fns.size, 0)
  assert.deepEqual(s.faults, [])
})

test('C2 get({ when }): the test at ready, then at each commit that changes the lens, never for one beside it; its first true resolves with that value and lets go; it shares a link\'s SUB (get.4; spec/READS.md pick 8)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1, m: 1 } })
  const link = f.data[K].connect()
  await link.ready
  const subs = s.subs.length
  const seen: unknown[] = []
  const p = f.data[K].n.get({ when: (v: unknown) => { seen.push(v); return (v as number) >= 3 } })
  await settle()
  assert.deepEqual(seen, [1], 'at ready')
  assert.equal(s.subs.length, subs, 'the link\'s SUB, shared')
  await f.set([K, 'm'], 2)
  await settle()
  assert.deepEqual(seen, [1], 'a commit beside the lens: no call')
  await f.set([K, 'n'], 2)
  await f.set([K, 'n'], 3)
  assert.equal(await p, 3)
  assert.deepEqual(seen, [1, 2, 3])
  await f.set([K, 'n'], 4)
  await settle()
  assert.deepEqual(seen, [1, 2, 3], 'let go: no call after')
  // True at ready: no wait. With no link before it, its own SUB, ended once it lets go.
  const { s: t, f: g } = await start()
  t.put({ [K]: { n: 5 } })
  const before = t.subs.length
  assert.deepEqual(await g.data[K].get({ when: (v: Record<string, number>) => v.n === 5 }), { n: 5 })
  assert.equal(t.subs.length, before + 1, 'one SUB')
  await settle()
  const ss = t.subs.at(-1) as ServerSub
  assert.ok(t.ends.some((e) => e.link === ss.link && e.end.sub === ss.sub.sub), 'let go: its SUB ended')
  // The root's value is every row.
  assert.deepEqual(await g.data.get({ when: (all: Record<string, unknown>) => K in all }), { [K]: { n: 5 } })
  assert.deepEqual(s.faults, [])
  assert.deepEqual(s.printed, [])
})

test('C2 get({ when }) over a link behind what this client has seen: an older value never passes; a plain get\'s answer is tested in its place, and the link\'s next commits as ever (positions.2; spec/READS.md pick 8)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const link = f.data[K].connect()
  await link.ready
  // The link's server falls behind: a fresh read gives what the link has not been sent.
  s.auto.deltas = false
  const missed = s.put({ [K]: { n: 2 } })
  assert.deepEqual(await f.data[K].get({ fresh: true }), { n: 2 })
  assert.deepEqual(link.value, { n: 1 }, 'the link is behind it')
  const seen: number[] = []
  const wait = (n: number): Promise<unknown> => f.data[K].n.get({ when: (v: unknown) => { seen.push(v as number); return v === n } })
  const reads = s.subs.filter((x: ServerSub) => x.sub.selector === ONE_READ).length
  const [old, now, next] = [wait(1), wait(2), wait(3)]
  await settle()
  assert.deepEqual(seen, [2, 2, 2], 'never tested on the older value')
  assert.equal(await now, 2)
  assert.equal(s.subs.filter((x: ServerSub) => x.sub.selector === ONE_READ).length, reads + 3, 'a trip each')
  // The link catches up, and a commit past it.
  s.deltaOf(subOf(s, PARTITION, K), [missed])
  s.auto.deltas = true
  s.put({ [K]: { n: 3 } })
  assert.equal(await next, 3)
  s.put({ [K]: { n: 1 } })
  assert.equal(await old, 1, 'the value come back')
  assert.deepEqual(s.faults, [])
})

test('C2 get({ when }) ends: a test that throws rejects with its throw; a timeout or a signal rejects aborted; a close rejects closed; a name into an array bad-path; each lets go (get.4; spec/READS.md picks 8, 23)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1, items: [1, 2] } })
  const boom = new Error('boom')
  let calls = 0
  const thrown = await f.data[K].n.get({ when: () => { calls++; throw boom } }).then(() => null, (e: unknown) => e)
  assert.equal(thrown, boom, 'its own throw')
  await f.set([K, 'n'], 2)
  await settle()
  assert.equal(calls, 1, 'let go')
  const t0 = s.now
  const late = f.data[K].n.get({ when: () => false, timeout: '1s' })
  await settle()
  s.quiet()
  assert.equal(s.client.due(), t0 + 1000)
  s.tick(t0 + 1000 - s.now)
  const el = await rejection(late)
  assert.equal(el.code, 'aborted')
  assert.match(el.message, /get\(\{ when \}\) waited past its timeout of 1000 ms/)
  const ac = new AbortController()
  const stopped = f.data[K].get({ when: () => false, signal: ac.signal })
  await settle()
  ac.abort()
  assert.equal((await rejection(stopped)).code, 'aborted')
  const named = await rejection(f.data[K].items.length.get({ when: () => true }))
  assert.equal(named.code, 'bad-path')
  // On a row held here too: its link ends after the wait reads its closed, so no line.
  const row = f.data[K].connect()
  await row.ready
  assert.equal((await rejection(f.data[K].items.length.get({ when: () => true }))).code, 'bad-path')
  row.disconnect()
  await settle()
  assert.equal(s.subs.filter((x) => x.sub.selector === PARTITION && !x.ended).length, 0, 'every SUB let go')
  const open = f.data[K].get({ when: () => false })
  await settle()
  await f.close()
  const ec = await rejection(open)
  assert.equal(ec.code, 'closed')
  assert.match(ec.message, /close\(\) while get\(\{ when \}\) waited/)
  assert.deepEqual(s.faults, [])
  assert.deepEqual(s.printed, [], 'a throw is the test\'s answer, no fault line')
})

// After the C2 rows that need get.4 on: switchAllOn() turns on a rule that RULE_OFF switched off.
test('C2 the markers bite: get.4 off, a when is not waited for', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  try {
    switchOff('get.4')
    let calls = 0
    assert.equal(await f.data[K].n.get({ when: () => { calls++; return false } }), 1, 'off: read once')
    assert.equal(calls, 0)
    assert.ok(offHits() > 0)
  } finally { switchAllOn() }
})

// ---- The floor it carries (positions.2) ----

test('positions come from a picture\'s place, a DELTA\'s slots touched, an END\'s earliest place and a refusal\'s current version, and a lower one never lowers them: a one-time read carries the highest (positions.2)', async () => {
  const floor = (s: Script, key: string): number | undefined => seqIn(subOf(s, ONE_READ, key).sub.cursor, slot(key))
  // A picture's place: a one-time read's own.
  {
    const { s, f } = await start()
    s.put({ [K]: 1 })
    s.put({ [K]: 2 })
    await f.data[K].get()
    assert.equal(floor(s, K), undefined, 'none seen yet')
    await f.data[K].get()
    assert.equal(floor(s, K), 2, 'a picture\'s place')
  }
  // A DELTA's slots touched: past the record it carries.
  {
    const { s, f } = await start()
    const p = f.data[K].connect()
    await p.ready
    deltaOn(s, subOf(s, PARTITION, K), [[slot(K), 7]], [change(K, 5, 'five')], EPOCH_MS)
    await go(s)
    p.disconnect()
    await settle()
    await f.data[K].get()
    assert.equal(floor(s, K), 7, 'a DELTA\'s slots touched')
  }
  // An END's earliest place; then a picture behind it lowers nothing.
  {
    const { s, f } = await start()
    s.put({ [K]: 1 })
    s.auto.subs = false
    const g = f.data[K].get()
    await settle()
    const r = subOf(s, ONE_READ, K)
    s.end(r.link, { sub: r.sub.sub, code: EXPIRED, where: null, earliest: [{ slot: slot(K), at: { epoch: 0, seq: 7 } }] })
    await go(s)
    await assert.rejects(Promise.resolve(g), (e: unknown) => e instanceof FeroError && e.code === 'expired')
    s.auto.subs = true
    assert.equal(await f.data[K].get(), 1)
    assert.equal(floor(s, K), 7, 'an END\'s earliest place')
    await f.data[K].get()
    assert.equal(floor(s, K), 7, 'the picture\'s place at 1 does not lower it')
  }
  // A refusal's current version.
  {
    const { s, f } = await start()
    s.auto.writes = false
    const w = f.set([K], 1)
    await settle()
    s.reply(s.kind('write').at(-1)!, { code: 50, current: { epoch: 0, seq: 4 } })
    s.flush()
    await assert.rejects(Promise.resolve(w), (e: unknown) => e instanceof FeroError && e.code === 'conflict')
    await f.data[K].get()
    assert.equal(floor(s, K), 4, 'a refusal\'s current version')
  }
})

test('P3 each place a call\'s answer names is a position seen: the next read of a row there carries it, and one over a link behind it takes a trip; an answer that names none, or was too late, moves nothing it does not say (positions.2; spec/METHODS.md pick 20)', async () => {
  const floor = (s: Script, key: string): number | undefined => seqIn(subOf(s, ONE_READ, key).sub.cursor, slot(key))
  const place = (key: string, seq: number): { slot: number, at: { epoch: number, seq: number } } => ({ slot: slot(key), at: { epoch: 0, seq } })
  const other = keyIn(1)
  const { s, f } = await start()
  s.put({ [K]: 1 })
  const link = f.data[K].connect()
  await link.ready
  s.auto.calls = false
  /** A call on K, answered so. */
  const call = async (more: Partial<Answer>): Promise<void> => {
    const c = f.data[K].go()
    await settle()
    s.reply(s.kind('call').at(-1)!, more)
    s.flush()
    await c
  }
  // The call's writes are in the log, and the link has not been sent them.
  s.auto.deltas = false
  s.put({ [K]: 2 })
  await call({ places: [] })
  assert.equal(await f.data[K].get(), 1, 'nothing named: what the link holds')
  await call({})
  assert.equal(await f.data[K].get(), 1, 'nothing written')
  await call({ places: [place(K, 2), place(other, 9)].sort((a, b) => a.slot - b.slot) })
  assert.equal(await f.data[K].get(), 2, 'past what the link holds')
  assert.equal(floor(s, K), 2)
  await f.data[other].get()
  assert.equal(floor(s, other), 9, 'a row of the other group too')
  await call({ places: [place(K, 1)] })
  await f.data[K].get()
  assert.equal(floor(s, K), 2, 'an older place lowers nothing')
  // Answered after its deadline, its places are seen all the same.
  const late = f.data[K].go(null, { timeout: 100 })
  await settle()
  const sent = s.kind('call').at(-1)!
  s.tick(100)
  await assert.rejects(Promise.resolve(late), (e: unknown) => e instanceof FeroError && e.code === 'timeout')
  s.reply(sent, { places: [place(other, 12)] })
  s.flush()
  await settle()
  await f.data[other].get()
  assert.equal(floor(s, other), 12, 'a late answer\'s')
  assert.deepEqual(s.faults, [])
})

test('a fenced\'s current is no position seen: the fence is a lock\'s token, the version of another row\'s write, which may sit in another slot or group (positions.2; spec/SURFACE.md 5.16)', async () => {
  const floor = (s: Script, key: string): number | undefined => seqIn(subOf(s, ONE_READ, key).sub.cursor, slot(key))
  const { s, f } = await start()
  s.auto.writes = false
  const w = f.set([K], 1, { if: { lock: { name: 'job', token: versionText(0, 1) } } })
  await settle()
  s.reply(s.kind('write').at(-1)!, { code: 51, current: { epoch: 0, seq: 40 } })
  s.flush()
  await assert.rejects(Promise.resolve(w), (e: unknown) => e instanceof FeroError && e.code === 'fenced' && e.current === versionText(0, 40))
  await f.data[K].get()
  assert.equal(floor(s, K), undefined, 'the fence is not a floor')
})

// ---- Its refusals (error-shape.1) ----

test('a one-time read whose check every server refuses rejects with that code, a FeroError, outcome refused', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  const g = f.data[K].get()
  await settle()
  const r = subOf(s, ONE_READ, K)
  s.wrongCluster.add('orders')
  const from = s.got.length
  s.drop(r.link)
  await go(s)
  const asked = (): string[] => s.got.slice(from).map((x) => x.address).sort()
  for (let k = 0; k < 9 && !(await settled(g)); k++) {
    s.tick(AGAIN_MS)
    await settle()
  }
  assert.deepEqual(asked(), ['a', 'b', 'c'], 'each is asked its check once')
  const e = await Promise.resolve(g).then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError && e.code === 'wrong-cluster' && e.outcome === 'refused', String(e))
  assert.deepEqual(e.key, [K])
})

test('a one-time read that stops with no wire code, a must-understand item in its fresh picture or a key with a number step, rejects ended, a FeroError, and prints one fault line', async () => {
  for (const bad of ['must', 'number'] as const) {
    const { s, f } = await start()
    s.auto.subs = false
    const g = f.data[K].get()
    await settle()
    if (bad === 'must') {
      // A row whose value carries a tag this client does not know: twice, the second in the fresh picture.
      const picture = (ss: ServerSub): Uint8Array => {
        const out = new Writer(64)
        putSnap(out, { sub: ss.sub.sub, first: true, last: true, place: [{ slot: slot(K), at: { epoch: 0, seq: 1 } }], rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: new Uint8Array([0xab, 0xcd]) }] })
        const b = out.copy()
        b[b.findIndex((x, i) => x === 10 && b[i + 1] === 2 && b[i + 2] === 0xab)] = 11
        return b
      }
      s.deliver(subOf(s, ONE_READ, K).link, frameOf(picture(subOf(s, ONE_READ, K))))
      await settle()
      s.deliver(subOf(s, ONE_READ, K).link, frameOf(picture(subOf(s, ONE_READ, K))))
      await settle()
    } else {
      const r = subOf(s, ONE_READ, K)
      s.snap(r.link, { sub: r.sub.sub, first: true, last: true, place: [{ slot: slot(K), at: { epoch: 0, seq: 1 } }], rows: [{ key: [K, 5], version: { epoch: 0, seq: 1 }, value: 1 }] })
      await go(s)
    }
    const e = await Promise.resolve(g).then(() => null, (x: unknown) => x)
    assert.ok(e instanceof FeroError && e.code === 'ended' && e.outcome === 'refused', `${bad}: ${String(e)}`)
    assert.deepEqual(e.key, [K], bad)
    assert.match(e.hint, /this client cannot read, so get\(\) cannot answer it/, `${bad}: its own hint, not the block's`)
    assert.equal(s.faults.length, 1, `${bad}: one named fault`)
    assert.equal(s.closed.length, 0, `${bad}: the link stays`)
  }
})

test('a row key no SUB can hold, past one frame or with a lone surrogate, is refused where get(), connect() or set(fn) is called, a FeroError; the client goes on sending (error-shape.1)', async () => {
  for (const [key, code] of [['x'.repeat(CAP), 'too-large'], ['\ud800', 'unencodable']] as const) {
    const { s, f } = await start()
    const isCode = (e: unknown): boolean => e instanceof FeroError && e.code === code && e.outcome === 'refused'
    await assert.rejects(async () => { await f.data[key].get() }, isCode, `get(): ${code}`)
    assert.throws(() => f.data[key].connect(), isCode, `connect(): ${code}`)
    await assert.rejects(async () => { await f.data[key].set(() => 1) }, isCode, `set(fn): ${code}`)
    assert.equal(s.subs.length, 0)
    const ack = await f.set([K], 1)
    assert.equal(ack.version, versionText(0, 1), 'a later write goes')
  }
})

test('the client\'s deadlines run at the first tick at or past each, the soonest first; one an earlier one drops does not run; one set as they run waits for a later tick', () => {
  const t = new Timers()
  const ran: string[] = []
  let dropD = (): void => {}
  t.add(500, () => { ran.push('a') })
  t.add(300, () => { ran.push('b') })
  t.add(210, () => { ran.push('c'); dropD(); t.add(501, () => { ran.push('later') }) })
  dropD = t.add(300, () => { ran.push('d') })
  assert.equal(t.next(), 210)
  t.tick(209)
  assert.deepEqual(ran, [])
  t.tick(500)
  assert.deepEqual(ran, ['c', 'b', 'a'], 'in deadline order; c dropped d, and set its own for later')
  assert.equal(t.next(), 501)
  t.tick(501)
  assert.deepEqual(ran, ['c', 'b', 'a', 'later'])
  assert.equal(t.next(), null)
})

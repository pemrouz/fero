// Selections against the scripted server (client DESIGN 2.8, 2.9; C-select in 5.3): what a
// `connect` sends (CL3), when it is ready, the handover between a whole and a partition, a later
// connect after a stop, and how a selection ends. Each test goes red on the mistake it names.
// Last, C8 (spec/READS.md pick 18): an operator left of `connect()` on the root.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { AGAIN_MS } from '../src/net.ts'
import { BAD_CURSOR, END_CODE, MOVED, RETRY } from '../src/codec/code.ts'
import { FeroError } from '../src/error.ts'
import { type LensHost, lens } from '../src/lens.ts'
import { offHits, switchAllOn, switchOff } from '../src/rule.ts'
import { ONE_READ, PARTITION, STATE, WHOLE } from '../src/codec/flow.ts'
import { EPOCH_MS, groupOfSlot, opened, rejection, settle, settled, throwsCode, type Any } from './script.ts'
import { K, J, M, X, slot, NONE, start, go, whole, subOf, seqIn, keeper, change, cursorOf, entriesIn, deltaOn, placed, placeOf, plain } from './reading.ts'

const isCode = (e: unknown, code: string): boolean => e instanceof FeroError && e.code === code

// ---- What a connect sends (CL3) ----

test('a whole resource is one SUB per group, selector 1, state mode, an empty cursor; it is ready only once every group\'s picture is in', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  const h = f.data.connect()
  await settle()
  assert.deepEqual(s.subs.map((x) => [x.sub.selector, x.sub.mode, x.sub.group, x.sub.cursor.length, x.sub.key]), [[WHOLE, STATE, 0, 0, null], [WHOLE, STATE, 1, 0, null]])
  assert.deepEqual([...s.subs[0]!.sub.resource], [...s.idOf('orders')], 'the resource id from its check')
  assert.deepEqual(s.subs.map((x) => x.sub.sub), [1, 2], 'a link counts its subscriptions from 1: sub 0 is the link\'s')
  s.answer(whole(s, 0))
  await go(s)
  assert.throws(() => h.value, (e: unknown) => e instanceof FeroError && e.code === 'not-ready', 'one group\'s picture is not the whole')
  assert.equal(await settled(h.ready), false)
  s.answer(whole(s, 1))
  await go(s)
  assert.equal(await h.ready, h)
  assert.deepEqual(Object.keys(h.value), [])
})

test('a later connect shares the selection: no SUB for a second connect of the root or of a row inside it (CL3)', async () => {
  const { s, f } = await start()
  const a = f.data.connect()
  const b = f.data.connect()
  await a.ready
  await b.ready
  assert.equal(s.subs.length, 2, 'one SUB per group, for both')
  f.data[K].connect()
  f.data[X].n.connect()
  await settle()
  assert.equal(s.subs.length, 2, 'a partition inside the whole sends none')
})

test('a partition outside a whole sends one SUB of selector 2, its key and its slot\'s cursor; inside a whole whose picture of its group is in, none', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const p = f.data[K].connect()
  await p.ready
  assert.equal(s.subs.length, 1)
  const ss = subOf(s, PARTITION, K)
  assert.deepEqual([ss.sub.mode, ss.sub.group, ss.sub.cursor.length], [STATE, groupOfSlot(slot(K)), 0])
  assert.deepEqual(p.value, { n: 1 })
  const w = f.data.connect()
  await w.ready
  f.data[J].connect()
  await settle()
  assert.equal(s.subs.filter((x) => x.sub.selector === PARTITION).length, 1, 'J sends no SUB: the whole holds its group')
})

test('a partition sends its own SUB while the whole\'s picture of its group is not in, or once a stop ended the whole (selection.4)', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  f.data.connect()
  await settle()
  f.data[K].connect()
  await settle()
  assert.equal(s.subs.filter((x) => x.sub.selector === PARTITION).length, 1, 'no picture of its group yet: its own SUB')
  const t = await start()
  const w = t.f.data.connect()
  await w.ready
  const w1 = whole(t.s, 1)
  t.s.end(w1.link, { sub: w1.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(t.s)
  t.f.data[X].connect()
  t.f.data[K].connect()
  await settle()
  assert.deepEqual(t.s.subs.filter((x) => x.sub.selector === PARTITION).map((x) => x.sub.key?.[0]), [X, K], 'X\'s group stopped, which ended the whole: each its own SUB')
})

test('a SUB goes only where the resource\'s check was answered: on a new link a hint goes first, and a hint refused there stops it with a named fault', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  const h = f.data.connect()
  await settle()
  const first = whole(s, 0)
  s.end(first.link, { sub: first.sub.sub, code: RETRY, where: null, earliest: null })
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  const again = whole(s, 0)
  assert.notEqual(again.address, first.address, 'it left that server')
  const hints = s.kind('hint').filter((g) => g.address === again.address)
  assert.equal(hints.length, 1, 'a hint with the check went first on the new link')
  assert.equal(hints[0]!.ask.check?.name, 'orders')
  // Now the group 1 subscription moves to a server whose check fails.
  s.wrongCluster.add('orders')
  const one = whole(s, 1)
  s.end(one.link, { sub: one.sub.sub, code: MOVED, where: 'c' === again.address ? 'b' : 'c', earliest: null })
  await go(s)
  const before = s.subs.length
  s.tick(AGAIN_MS)
  await settle()
  assert.equal(s.subs.length, before, 'no SUB where the check failed')
  assert.ok(s.faults.some((e) => e instanceof Error && /check/.test(e.message)), 'one named fault')
  // Its picture had not come: ready rejects with the check's code (connect.8).
  const e = await rejection(h.ready)
  assert.ok(e instanceof FeroError && e.code === 'wrong-cluster', String(e))
})

test('a check on a link told moved sends the SUB that waits for it to the server named, and is not asked there again', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  f.data.connect()
  await settle()
  const first = whole(s, 0)
  s.auto.hints = false
  s.end(first.link, { sub: first.sub.sub, code: MOVED, where: 'c', earliest: null })
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  const hints = s.kind('hint').filter((g) => g.address === 'c')
  assert.equal(hints.length, 1, 'the check goes first on the new link')
  const before = s.subs.length
  s.auto.hints = true
  s.reply(hints[0]!, { code: MOVED, where: 'b', retryAfter: 0 })
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  assert.deepEqual(s.subs.slice(before).map((x) => [x.address, x.sub.group]), [['b', 0]], 'the SUB went to the server the check\'s moved named')
  s.tick(AGAIN_MS)
  await settle()
  assert.equal(s.kind('hint').filter((g) => g.address === 'c').length, 1, 'no second check at c')
  assert.deepEqual(s.faults, [])
})

// ---- Ready, and the floor this process holds (M-mono) ----

test('a whole\'s picture names no slot that nothing was written to: it is ready without them, but not while one was seen written here (selection.1; positions.2)', async () => {
  for (const seen of [false, true]) {
    const { s, f } = await start()
    if (seen) await f.set([M], { n: 1 })
    s.auto.subs = false
    const w = f.data.connect()
    await settle()
    const w0 = whole(s, 0)
    s.answer(whole(s, 1))
    s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: [], at: { epoch: 0, index: 0, count: 0 }, rows: [] })
    await go(s)
    assert.equal(await settled(w.ready), !seen)
    if (!seen) s.put({ [M]: { n: 1 } })
    s.deltaOf(w0, [s.book().batches[0]!])
    await go(s)
    assert.equal(await settled(w.ready), true)
    assert.deepEqual([plain(w.value), entriesIn(w.cursor)], [{ [M]: { n: 1 } }, [1, 0]])
    assert.deepEqual([s.faults, s.ends], [[], []])
  }
})

test('a whole\'s cursor never goes back: a run at or below its entry moves neither it nor a row (subscribe.16)', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  const w = f.data.connect()
  await settle()
  const w0 = whole(s, 0)
  s.answer(whole(s, 1))
  s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: [{ slot: slot(K), at: { epoch: 0, seq: 3 } }], at: { epoch: 0, index: 5, count: 0 }, rows: [{ key: [K], version: { epoch: 0, seq: 3 }, value: { n: 3 } }] })
  await go(s)
  for (const [index, seq] of [[4, 2], [5, 3], [6, 4]] as const) {
    s.delta(w0.link, { sub: w0.sub.sub, touched: [{ slot: slot(K), at: { epoch: 0, seq } }], whole: true, runs: [{ timeStep: 1, index, records: [change(K, seq, { n: seq })] }] })
    await go(s)
    assert.deepEqual([plain(w.value), entriesIn(w.cursor)], [{ [K]: { n: Math.max(3, seq) } }, [Math.max(5, index), 0]], `a run of entry ${index}`)
  }
  assert.deepEqual([s.faults, s.ends], [[], []])
})

test('a DELTA or a picture that names entries on a row\'s link, or none on a whole\'s, is that link\'s fault', async () => {
  for (const root of [true, false]) {
    for (const verb of ['delta', 'snap'] as const) {
      const { s, f } = await start()
      if (verb === 'snap') s.auto.subs = false
      const h = root ? f.data.connect() : f.data[K].connect()
      if (verb === 'delta') await h.ready
      await settle()
      const ss = root ? whole(s, 0) : subOf(s, PARTITION, K)
      const touched = [{ slot: slot(K), at: { epoch: 0, seq: 1 } }]
      if (verb === 'delta') s.delta(ss.link, { sub: ss.sub.sub, touched, whole: !root, runs: [{ timeStep: 1, index: root ? undefined : 1, records: [change(K, 1, { n: 1 })] }] })
      else s.snap(ss.link, { sub: ss.sub.sub, first: true, last: true, place: touched, at: root ? null : { epoch: 0, index: 1, count: 0 }, rows: [] })
      await go(s)
      assert.equal(s.faults.length, 1, `${root ? 'root' : 'row'}, ${verb}`)
      assert.match(String(s.faults[0]), /of another selector/)
      if (verb === 'delta') assert.deepEqual({ ...h.value as object }, {})
    }
  }
})

test('an older picture takes a whole that is not ready back: a slot it leaves out holds nothing again, so the record there is taken (subscribe.13)', async () => {
  const { s, f } = await start()
  s.put({ [M]: { n: 1 } })
  s.auto.subs = false
  const w = f.data.connect()
  await settle()
  s.answer(whole(s, 0))
  await go(s)
  // A record the client cannot place asks for a fresh picture; a copy that is behind sends one.
  deltaOn(s, whole(s, 0), [[slot(M), 1]], [{ seq: 1, more: NONE, body: { kind: 'skipped', code: 5, bits: 0 }, tail: NONE }])
  await go(s)
  const again = whole(s, 0)
  assert.equal(placed(again), false)
  s.snap(again.link, { sub: again.sub.sub, first: true, last: true, place: [], at: { epoch: 0, index: 0, count: 0 }, rows: [] })
  for (const x of s.live()) if (x.sub.group === 1) s.answer(x)
  await go(s)
  assert.equal(await settled(w.ready), false, 'behind what it saw')
  s.deltaOf(again, [s.book().batches[0]!])
  await go(s)
  assert.deepEqual([await settled(w.ready), plain(w.value)], [true, { [M]: { n: 1 } }])
})

test('a whole whose picture is behind this process\'s floor is not ready until its DELTAs reach it; get() meanwhile makes a trip', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  await f.set([K], { n: 2 })
  s.auto.subs = false
  const w = f.data.connect()
  await settle()
  s.answer(whole(s, 1))
  const w0 = whole(s, 0)
  // A lagging copy's picture: K at 1, where this process's own write is at 2.
  s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: { n: 1 } }] })
  await go(s)
  assert.equal(await settled(w.ready), false, 'not ready behind the floor')
  assert.throws(() => w.value, (e: unknown) => e instanceof FeroError && e.code === 'not-ready')
  s.auto.subs = true
  const before = s.subs.length
  assert.deepEqual(await f.data[K].get(), { n: 2 }, 'never the older row')
  assert.equal(s.subs.length, before + 1, 'a trip')
  w0.live = true
  s.deltaOf(w0, [s.book().batches[1]!])
  await go(s)
  await w.ready
  assert.deepEqual(w.value[K], { n: 2 })
})

test('a whole behind the floor is not ready at a DELTA short of it: floor 3, a DELTA to 2', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  await f.set([K], { n: 2 })
  await f.set([K], { n: 3 })
  s.auto.subs = false
  const w = f.data.connect()
  await settle()
  s.answer(whole(s, 1))
  const w0 = whole(s, 0)
  s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: { n: 1 } }] })
  await go(s)
  w0.live = true
  s.deltaOf(w0, [s.book().batches[1]!])
  await go(s)
  assert.equal(await settled(w.ready), false, 'at 2, short of 3')
  s.deltaOf(w0, [s.book().batches[2]!])
  await go(s)
  await w.ready
  assert.deepEqual(w.value[K], { n: 3 })
})

test('a partition that reads a whole behind this process\'s floor is ready once the whole reaches it; a root get() waits for it too', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  s.auto.deltas = false
  const ack = f.set([K], { n: 2 })
  const ackJ = f.set([J], 'j')
  await settle()
  assert.equal(await settled(ack), false, 'the whole has not reached it')
  const p = f.data[K].connect()
  await settle()
  assert.equal(await settled(p.ready), false, 'the whole is behind the floor in K\'s slot')
  const all = f.data.get()
  assert.equal(await settled(all), false, 'the root read waits')
  s.deltaOf(whole(s, 0), s.book().batches.slice(-2))
  await go(s)
  await p.ready
  assert.deepEqual(p.value, { n: 2 })
  assert.deepEqual(await all, { [K]: { n: 2 }, [J]: 'j' })
  await ack
  await ackJ
})

test('a partition\'s own picture behind this process\'s floor is not taken: it goes again elsewhere after 200 ms', async () => {
  const { s, f } = await start()
  await f.set([K], 1)
  s.auto.subs = false
  const k = keeper()
  const p = f.data[K].connect(k.fn)
  await settle()
  const ps = subOf(s, PARTITION, K)
  s.snap(ps.link, { sub: ps.sub.sub, first: true, last: true, place: [{ slot: slot(K), at: { epoch: 0, seq: 0 } }], rows: [] })
  await go(s)
  assert.equal(await settled(p.ready), false, 'not taken')
  assert.deepEqual(s.ends.map((e) => [e.link, e.end.sub]), [[ps.link, ps.sub.sub]])
  s.auto.subs = true
  s.tick(AGAIN_MS)
  await settle()
  const again = subOf(s, PARTITION, K)
  assert.notEqual(again.address, ps.address, 'elsewhere')
  await p.ready
  assert.equal(p.value, 1)
  assert.deepEqual(k.got.map((x) => x.v), [1], 'the app never saw the row go back')
})

test('a ready whole\'s fresh picture behind this process\'s floor is not taken: it goes again elsewhere, and the older row is never shown', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const k = keeper()
  const h = f.data.connect(k.fn)
  await h.ready
  await f.set([K], { n: 2 })
  assert.deepEqual(h.value[K], { n: 2 })
  // A skipped record on the whole link: a fresh picture at the same server, from a copy at 1.
  s.auto.subs = false
  const w0 = whole(s, 0)
  deltaOn(s, w0, [[slot(K), 2]], [{ seq: 2, more: NONE, body: { kind: 'skipped', code: 5, bits: 0 }, tail: NONE }])
  await go(s)
  const fresh = whole(s, 0)
  assert.deepEqual(fresh.sub.cursor, [])
  s.snap(fresh.link, { sub: fresh.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: { n: 1 } }] })
  await go(s)
  assert.deepEqual(h.value[K], { n: 2 }, 'not the row at 1')
  assert.ok(s.ends.some((e) => e.link === fresh.link && e.end.sub === fresh.sub.sub), 'it leaves that copy')
  s.auto.subs = true
  s.tick(AGAIN_MS)
  await settle()
  assert.notEqual(whole(s, 0).address, fresh.address, 'elsewhere')
  assert.deepEqual(h.value[K], { n: 2 })
  assert.deepEqual(k.got.map((x) => (x.v as Any)[K]), [{ n: 1 }, { n: 2 }], 'the row never went back to 1')
})

// ---- The handover (selection.4, .5) ----

test('the handover: a partition ahead of a whole\'s picture sends its END as it comes and leaves its row with its own place; the whole passes over that row\'s records up to there, and is ready once it is there, no row newer than its cursor (selection.4; positions.2)', async () => {
  for (const ended of [false, true]) {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    s.put({ [K]: { n: 2 } })
    s.put({ [K]: { n: 3 } })
    const p = f.data[K].connect()
    await p.ready
    const own = subOf(s, PARTITION, K)
    s.auto.subs = false
    const h = f.data.connect()
    await settle()
    s.answer(whole(s, 1))
    const w = whole(s, 0)
    s.snap(w.link, { sub: w.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: { n: 1 } }] })
    await go(s)
    assert.equal(own.ended, true, 'its own SUB ends')
    // The row's own sequence: a partition's place, and the whole's entry, each of whose here is a write to K.
    const at = (h: Any): number | undefined => (h === p ? seqIn(cursorOf(h.cursor).place, slot(K)) : entriesIn(h.cursor)[0])
    assert.deepEqual([plain(p.value), at(p), await settled(h.ready)], [{ n: 3 }, 3, false], 'it keeps its row and its place; the whole waits for it')
    if (ended) p.disconnect()
    await settle()
    // The record after comes before the whole is there. The one between is passed over.
    s.put({ [K]: { n: 4 } })
    w.live = true
    const seen: unknown[] = []
    h.ready.then(() => { seen.push(plain(h.value), at(h)) })
    for (const i of [1, 2, 3]) {
      s.deltaOf(w, [s.book().batches[i]!])
      await go(s)
      seen.push(...(ended ? [] : [plain(p.value), at(p)]))
    }
    assert.deepEqual(seen, ended ? [{ [K]: { n: 3 } }, 3] : [{ n: 3 }, 3, { [K]: { n: 3 } }, 3, { n: 3 }, 3, { n: 4 }, 4])
    assert.deepEqual([plain(h.value), at(h)], [{ [K]: { n: 4 } }, 4])
  }
})

test('a whole that ends while a partition\'s row is ahead of it gives the partition back with its row, and its SUB goes from the row\'s place, not the whole\'s (selection.5; positions.2)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [K]: { n: 2 } })
  const p = f.data[K].connect()
  await p.ready
  s.auto.subs = false
  const h = f.data.connect()
  await settle()
  const w = whole(s, 0)
  s.snap(w.link, { sub: w.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: { n: 1 } }] })
  await go(s)
  h.disconnect()
  await settle()
  assert.deepEqual([plain(p.value), seqIn(subOf(s, PARTITION, K).sub.cursor, slot(K))], [{ n: 2 }, 2])
})

test('the handover at once: a whole\'s picture at or past the partition\'s cursor ends its SUB', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const p = f.data[K].connect()
  await p.ready
  const ps = subOf(s, PARTITION, K)
  const w = f.data.connect()
  await w.ready
  assert.deepEqual(s.ends.map((e) => [e.link, e.end.sub]), [[ps.link, ps.sub.sub]])
  s.put({ [K]: { n: 2 } })
  await settle()
  assert.deepEqual(p.value, { n: 2 })
})

test('a partition the whole hands over to again reads it from the floor it holds then, not the one it held before it left (selection.5)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const a = f.data.connect()
  await a.ready
  s.auto.deltas = false
  await settle()
  f.set([K], { n: 2 })
  await settle()
  const k = keeper()
  const p = f.data[K].connect(k.fn)
  await settle()
  // The whole ends before it reaches the floor, 2: the partition goes on its own, its picture held.
  s.auto.subs = false
  a.disconnect()
  await settle()
  // A write raises the floor to 3; then a new whole's picture comes from a copy at 2.
  f.set([K], { n: 3 })
  await settle()
  const b = f.data.connect()
  await settle()
  s.answer(whole(s, 1))
  const w0 = whole(s, 0)
  s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 2 }), rows: [{ key: [K], version: { epoch: 0, seq: 2 }, value: { n: 2 } }] })
  await go(s)
  assert.equal(await settled(p.ready), false, 'the whole is at 2, behind the floor of 3')
  w0.live = true
  s.deltaOf(w0, [s.book().batches.at(-1)!])
  await go(s)
  await b.ready
  await p.ready
  assert.deepEqual(p.value, { n: 3 })
  assert.deepEqual(k.got.map((x) => x.v), [{ n: 3 }], 'the app never saw the row at 2')
})

test('when the whole ends, a partition it covered subscribes again from the whole\'s place for its slot, its row kept (selection.5)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [K]: { n: 2 } })
  s.put({ [J]: { n: 3 } })
  const w = f.data.connect()
  await w.ready
  const p = f.data[K].connect()
  await p.ready
  assert.equal(s.subs.length, 2)
  w.disconnect()
  await settle()
  const ps = subOf(s, PARTITION, K)
  assert.deepEqual(ps.sub.cursor, [{ slot: slot(K), at: { epoch: 0, seq: 2 } }])
  assert.deepEqual(p.value, { n: 2 })
  assert.deepEqual(s.client.reads.held('orders'), [K], 'J, held by no selection now, is removed')
  s.put({ [K]: { n: 4 } })
  await settle()
  assert.deepEqual(p.value, { n: 4 })
})

test('when a stop ends the whole, each partition it covered subscribes on its own, its row kept; the rows no one holds are let go (selection.5; subscribe.27)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [X]: { n: 2 } })
  s.put({ [J]: { n: 3 } })
  const w = f.data.connect()
  await w.ready
  const pk = f.data[K].connect()
  const px = f.data[X].connect()
  await pk.ready
  await px.ready
  assert.equal(s.subs.length, 2)
  const w1 = whole(s, 1)
  s.end(w1.link, { sub: w1.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(s)
  await settle()
  assert.deepEqual(s.subs.filter((x) => x.sub.selector === PARTITION).map((x) => x.sub.key?.[0]).sort(), [K, X].sort())
  assert.deepEqual([pk.value, px.value], [{ n: 1 }, { n: 2 }])
  assert.deepEqual(s.ends.map((x) => x.end.sub), [whole(s, 0).sub.sub], 'END on the group that went on')
  assert.deepEqual(s.client.reads.held('orders').sort(), [K, X].sort(), 'J, which only the whole held, is let go')
  const e = await rejection(w.closed)
  assert.ok(e instanceof FeroError && e.code === 'bad-cursor', String(e))
})

test('a partition not ready yet, reading a whole behind the floor, is ready once the whole ends, by a disconnect or a stop: it takes one fresh picture, and a write under it resolves (selection.5)', async () => {
  for (const how of ['disconnect', 'bad-cursor'] as const) {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const w = f.data.connect()
    await w.ready
    s.auto.deltas = false
    const ack = f.set([K], { n: 2 })
    await settle()
    const p = f.data[K].connect()
    await settle()
    assert.equal(await settled(p.ready), false, `${how}: the whole is behind the floor in K's slot`)
    s.auto.deltas = true
    if (how === 'disconnect') {
      w.disconnect()
    } else {
      const w0 = whole(s, 0)
      s.end(w0.link, { sub: w0.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    }
    await go(s)
    s.tick(AGAIN_MS)
    await settle()
    assert.equal(await settled(p.ready), true, `${how}: its picture makes it ready`)
    assert.deepEqual(p.value, { n: 2 }, how)
    assert.equal(await settled(ack), true, `${how}: the write under it resolves`)
    assert.deepEqual(subOf(s, PARTITION, K).sub.cursor, [], `${how}: one fresh picture, not the whole's place`)
    const later = f.set([K], { n: 3 })
    await settle()
    assert.equal(await settled(later), true, `${how}: a later write resolves`)
    assert.deepEqual(p.value, { n: 3 }, how)
  }
})

// ---- A later connect after a stop (hold.1) ----

test('a later connect after a stop is a new selection with SUBs of its own, each group or the partition as one picture (hold.1)', async () => {
  // A whole stopped for group 0 before its picture: its ready rejects, and the next connect sends both groups.
  {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    s.auto.subs = false
    const a = f.data.connect()
    await settle()
    s.answer(whole(s, 1))
    const w0 = whole(s, 0)
    s.end(w0.link, { sub: w0.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    assert.equal(s.faults.length, 1)
    assert.ok(isCode(await rejection(a.ready), 'bad-cursor'))
    const n = s.subs.length
    const b = f.data.connect()
    await settle()
    assert.equal(s.subs.length, n + 2, 'a SUB a group')
    s.answer(whole(s, 0))
    s.answer(whole(s, 1))
    await go(s)
    await b.ready
    assert.deepEqual(b.value[K], { n: 1 })
  }
  // A ready whole stopped for group 0: the next connect reads the rows the server holds now.
  {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const a = f.data.connect()
    await a.ready
    const w0 = whole(s, 0)
    s.end(w0.link, { sub: w0.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    s.put({ [K]: { n: 2 } })
    await settle()
    const b = f.data.connect()
    await b.ready
    assert.equal(s.subs.length, 4)
    assert.deepEqual(b.value[K], { n: 2 })
    assert.ok(isCode(await rejection(a.closed), 'bad-cursor'))
  }
  // A partition whose own SUB stopped: the next connect on it is a new partition.
  {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const p = f.data[K].connect()
    await p.ready
    const ps = subOf(s, PARTITION, K)
    s.end(ps.link, { sub: ps.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    s.put({ [K]: { n: 2 } })
    await settle()
    const q = f.data[K].connect()
    await q.ready
    assert.notEqual(subOf(s, PARTITION, K), ps)
    assert.deepEqual(q.value, { n: 2 })
    assert.ok(isCode(await rejection(p.closed), 'bad-cursor'))
  }
})

test('a partition that handed over hears no late END of the SUB it left, and a later connect on it sends none: it reads the whole\'s rows', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [K]: { n: 2 } })
  const p = f.data[K].connect()
  await p.ready
  const ps = subOf(s, PARTITION, K)
  s.auto.subs = false
  const w = f.data.connect()
  await settle()
  s.answer(whole(s, 1))
  const w0 = whole(s, 0)
  // The whole's picture is at 1 in K's slot, behind the partition at 2, which hands over; a stop of its SUB is on its way.
  s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: { n: 1 } }] })
  await go(s)
  s.end(ps.link, { sub: ps.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(s)
  assert.equal(await settled(p.closed), false)
  const q = f.data[K].connect()
  await settle()
  assert.equal(s.subs.filter((x) => x.sub.selector === PARTITION).length, 1, 'no SUB of its own')
  assert.deepEqual(q.value, { n: 2 }, 'ready at once, its row at the floor')
  w0.live = true
  s.deltaOf(w0, [s.book().batches[1]!])
  await go(s)
  await w.ready
  s.auto.subs = true
  s.put({ [K]: { n: 3 } })
  await settle()
  assert.deepEqual([p.value, q.value], [{ n: 3 }, { n: 3 }], 'they follow the whole')
  assert.deepEqual(s.faults, [])
})

// ---- How a selection ends ----

test('the last disconnect sends END on each subscription at once, and the rows no selection holds are removed; disconnect twice is safe (subscribe.27)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [X]: { n: 2 } })
  const a = f.data.connect()
  const b = f.data.connect()
  await a.ready
  a.disconnect()
  await settle()
  assert.equal(s.ends.length, 0, 'b still holds it')
  b.disconnect()
  b.disconnect()
  await settle()
  assert.deepEqual(s.ends.map((e) => [e.end.sub, e.end.code]).sort(), [[1, END_CODE], [2, END_CODE]])
  assert.deepEqual(s.client.reads.held('orders'), [])
  assert.equal(s.client.reads.live, 0)
  await a.closed
  await b.closed
  const c = f.data.connect()
  await c.ready
  assert.equal(s.subs.length, 4, 'a new selection, new SUBs')
})

test('a kept handle\'s cursor says the place it ended at: a partition that read the whole\'s rows too, once both ended', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  const p = f.data[K].connect()
  await p.ready
  s.put({ [K]: { n: 2 } })
  await settle()
  const [whole, part] = [w.cursor, p.cursor]
  p.disconnect()
  assert.equal(p.cursor, part)
  w.disconnect()
  await settle()
  assert.equal(p.cursor, part)
  assert.equal(w.cursor, whole)
})

test('close ends the selections with their ENDs, settles their handles\' closed and refuses a read in flight closed', async () => {
  const { s, f } = await start()
  // A second resource keeps the links up.
  await opened(s, 'items')
  const h = f.data[K].connect()
  await h.ready
  s.auto.subs = false
  const g = f.data[X].n.get()
  await settle()
  await f.close()
  await settle()
  await h.closed
  const e = await Promise.resolve(g).then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError && e.code === 'closed' && e.outcome === 'refused', String(e))
  assert.equal(s.client.reads.live, 0)
  assert.deepEqual(s.ends.map((x) => x.end.sub).sort(), s.subs.map((x) => x.sub.sub).sort(), 'an END for each SUB')
})

test('a callback that disconnects its whole mid-DELTA: the DELTA\'s later runs are not folded, and no row comes back after the prune', async () => {
  const { s, f } = await start()
  let h: Any = null
  let calls = 0
  h = f.data.connect(() => {
    calls++
    if (calls === 2) h.disconnect()
  })
  await h.ready
  await settle()
  const w0 = whole(s, 0)
  s.delta(w0.link, {
    sub: w0.sub.sub, touched: [{ slot: slot(K), at: { epoch: 0, seq: 1 } }, { slot: slot(J), at: { epoch: 0, seq: 1 } }],
    runs: [{ timeStep: EPOCH_MS, records: [change(K, 1, 1)] }, { timeStep: 1, records: [change(J, 1, 2)] }],
  })
  await go(s)
  assert.equal(calls, 2, 'no call after the disconnect')
  assert.deepEqual(s.client.reads.held('orders'), [], 'no selection holds a row')
  assert.equal(s.client.reads.live, 0)
  assert.equal(s.faults.length, 0)
})

test('a whole that its own callback disconnects, after a partition behind it handed over: the partition subscribes again and follows later writes', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [K]: { n: 2 } })
  const p = f.data[K].connect()
  await p.ready
  const ps = subOf(s, PARTITION, K)
  s.auto.subs = false
  let w: Any = null
  w = f.data.connect((_v: unknown, c: Any) => { if (!c.first) w.disconnect() })
  await settle()
  s.answer(whole(s, 1))
  const w0 = whole(s, 0)
  // The whole's picture is behind the partition in K's slot: the whole is not ready yet.
  s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: { n: 1 } }] })
  await go(s)
  w0.live = true
  // One DELTA reaches the partition's cursor: the whole is ready and the partition hands over.
  deltaOn(s, w0, [[slot(K), 2], [slot(J), 1]], [change(K, 2, { n: 2 }), change(J, 1, 'j')], EPOCH_MS)
  await go(s)
  await w.ready
  assert.ok(s.ends.some((e) => e.link === ps.link && e.end.sub === ps.sub.sub), 'handed over')
  // The next commit's callback disconnects the whole: the partition subscribes again.
  s.auto.subs = true
  s.put({ [K]: { n: 3 } })
  await settle()
  assert.equal(seqIn(subOf(s, PARTITION, K).sub.cursor, slot(K)), 3, 'from the whole\'s place')
  s.put({ [K]: { n: 4 } })
  await settle()
  assert.deepEqual(p.value, { n: 4 }, 'it follows later writes')
  assert.deepEqual(await f.data[K].get(), { n: 4 })
  assert.equal(s.faults.length, 0)
})

test('close() inside a callback, with a second DELTA for the same subscription in the frame: it is dropped, with no fault', async () => {
  const { s, f } = await start()
  // A second resource keeps the links up.
  await opened(s, 'items')
  let n = 0
  const h = f.data.connect((_v: unknown, c: Any) => { if (!c.first && ++n === 1) f.close() })
  await h.ready
  await settle()
  const w0 = whole(s, 0)
  deltaOn(s, w0, [[slot(K), 1]], [change(K, 1, 1)], EPOCH_MS)
  deltaOn(s, w0, [[slot(J), 1]], [change(J, 1, 2)])
  await go(s)
  assert.equal(n, 1)
  assert.deepEqual(s.faults, [])
  assert.deepEqual(s.closed, [])
  assert.equal(s.client.reads.live, 0)
})

test('a partition\'s callback that disconnects as the whole\'s first picture goes in takes only its own hold: the whole keeps every row of the group (hold.1)', async () => {
  const { s, f } = await start()
  s.put({ [K]: 1, [J]: 2 })
  const p = f.data[K].connect((_v: unknown, c: Any) => { if (!c.first) p.disconnect() })
  await p.ready
  await settle()
  s.auto.deltas = false
  s.put({ [K]: 3 })
  // The whole's picture brings K at 2, so the partition's callback runs as the picture goes in.
  const w = f.data.connect()
  await w.ready
  assert.deepEqual(plain(w.value), { [K]: 3, [J]: 2 })
  assert.equal(await f.data[J].get(), 2)
  assert.equal(s.faults.length, 0)
})

test('a callback that connects a partition as the whole\'s first picture goes in: the partition reads the whole\'s rows and sends no SUB (selection.4)', async () => {
  const { s, f } = await start()
  s.put({ [K]: 1, [J]: 2 })
  let j: Any = null
  f.data[K].connect((_v: unknown, c: Any) => { if (!c.first) j = f.data[J].connect() })
  await settle()
  s.auto.deltas = false
  s.put({ [K]: 3 })
  await f.data.connect().ready
  await j.ready
  assert.equal(j.value, 2)
  assert.deepEqual(s.live().map((x) => x.sub.selector), [WHOLE, WHOLE])
})

test('a partition that ends ahead of the whole leaves its row: the whole\'s callback never sees the row go back (positions.2)', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  s.auto.deltas = false
  s.put({ [K]: 1 })
  s.put({ [K]: 2 })
  const p = f.data[K].connect()
  await settle()
  const ps = subOf(s, PARTITION, K)
  s.answer(ps)
  await go(s)
  const got: unknown[] = []
  const w = f.data.connect((v: Any) => { got.push(v[K]) })
  await settle()
  s.answer(whole(s, 1))
  const w0 = whole(s, 0)
  // The partition is at 2, then goes on to 4; the whole's picture comes from a copy at 1.
  deltaOn(s, ps, [[slot(K), 4]], [change(K, 3, 3), change(K, 4, 4)], EPOCH_MS)
  s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: 1 }] })
  await go(s)
  assert.equal(p.value, 4)
  deltaOn(s, w0, [[slot(K), 2]], [change(K, 2, 2)], EPOCH_MS)
  await go(s)
  p.disconnect()
  deltaOn(s, w0, [[slot(K), 3]], [change(K, 3, 3)])
  deltaOn(s, w0, [[slot(K), 4]], [change(K, 4, 4)])
  await go(s)
  await w.ready
  assert.deepEqual(got, [4], 'one call, the row as the partition left it')
  assert.equal(s.faults.length, 0)
})

test('a partition that ends ahead of a whole not ready yet: a second picture from behind it, and the records up to where it ended, put no old row back (positions.2)', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  s.auto.deltas = false
  s.put({ [K]: 1 })
  s.put({ [K]: 2 })
  const p = f.data[K].connect()
  await settle()
  s.answer(subOf(s, PARTITION, K))
  await go(s)
  const w = f.data.connect()
  await settle()
  const late = (): void => {
    const x = whole(s, 0)
    s.snap(x.link, { sub: x.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: 1 }] })
  }
  late()
  await go(s)
  p.disconnect()
  // The copy ends the subscription, and the next one, behind too, gives a picture again.
  const first = whole(s, 0)
  s.end(first.link, { sub: first.sub.sub, code: RETRY, where: null, earliest: null })
  first.ended = true
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  assert.notEqual(whole(s, 0), first)
  late()
  deltaOn(s, whole(s, 0), [[slot(K), 2]], [change(K, 2, 2)], EPOCH_MS)
  s.answer(whole(s, 1))
  await go(s)
  await w.ready
  assert.equal(w.value[K], 2)
  assert.equal(s.faults.length, 0)
})

test('a partition that ends before the whole\'s picture is in takes its row with it: the picture\'s row, from behind it, goes in and is brought up to date (hold.1)', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  s.auto.deltas = false
  s.put({ [K]: 1 })
  s.put({ [K]: 2 })
  const p = f.data[K].connect()
  await settle()
  s.answer(subOf(s, PARTITION, K))
  await go(s)
  const w = f.data.connect()
  await settle()
  p.disconnect()
  await settle()
  const x = whole(s, 0)
  s.snap(x.link, { sub: x.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: 1 }] })
  deltaOn(s, x, [[slot(K), 2]], [change(K, 2, 2)], EPOCH_MS)
  s.answer(whole(s, 1))
  await go(s)
  await w.ready
  assert.equal(w.value[K], 2)
  assert.equal(s.faults.length, 0)
})

// ---- What holds a live process (spec/SHELL.md 2.12) ----

test('waits(): a get() with no answer holds, and lets go once it is answered; a write\'s done parked for a selection holds, and lets go once the selection has its version', async () => {
  {
    const { s, f } = await start()
    assert.equal(s.client.waits(), false, 'idle: nothing waits')
    s.auto.subs = false
    const g = f.data[K].get()
    await settle()
    assert.equal(s.client.waits(), true, 'a get() with no answer holds')
    s.answer(subOf(s, ONE_READ, K))
    await go(s)
    assert.equal(await g, undefined, 'no row')
    assert.equal(s.client.waits(), false, 'answered: it lets go')
  }
  {
    const { s, f } = await start()
    const h = f.data.connect()
    await h.ready
    s.auto.deltas = false
    const w = f.set([K], { n: 1 })
    await settle()
    assert.ok(s.kind('write').at(-1)!.answered, 'its done came')
    assert.equal(await settled(w), false, 'it waits for the selection')
    assert.equal(s.client.waits(), true, 'a done parked for a selection holds')
    s.deltaOf(whole(s, 0), [s.book().batches.at(-1)!])
    await go(s)
    await w
    assert.equal(s.client.waits(), true, 'resolved, but the connect() link is open: it holds (2.12, "An open connect() holds its process until it ends")')
    h.disconnect()
    assert.equal(s.client.waits(), false, 'the link ended: it lets go')
  }
})

// ---- Left of connect() (C8; `line.1`, `.2`, spec/READS.md pick 18) ----

/** The operators, API 3.9's list; the four that run right of `connect()` alone come last. */
const OPS = ['eq', 'in', 'gt', 'gte', 'lt', 'lte', 'between', 'az', 'za', 'by', 'group', 'distinct', 'length',
  'sum', 'avg', 'min', 'max', 'median', 'filter', 'map'] as const
const RIGHT = ['limit', 'reverse', 'byFn', 'lookup'] as const

/** What `fn()` throws, which must be a FeroError. */
const thrown = (fn: () => unknown): FeroError => {
  try { fn() } catch (e) { assert.ok(e instanceof FeroError, String(e)); return e }
  assert.fail('it did not throw')
}

/** A host of a process where every row is held, as a server's handler is: nothing may be asked of it. */
const everyRow = (): LensHost => {
  const no = (): never => assert.fail('nothing is asked')
  return { name: 'orders', every: true, write: no, touch: no, call: no, get: no, connect: no, changes: no, past: no }
}

test('C8 left of connect() only plain data: limit, reverse, byFn and lookup, and a function as an argument, are unencodable at the call; nothing is sent (line.1)', async () => {
  const { s, f } = await start()
  const asks = [s.got.length, s.subs.length]
  for (const op of RIGHT) {
    const e = thrown(() => f.data[op]('n', 10))
    assert.equal(e.code, 'unencodable', op)
    assert.match(e.message, new RegExp(`${op}\\(\\) left of connect\\(\\)`), op)
    assert.match(e.hint, /right of connect\(\)/, op)
  }
  const fn = (r: Any): boolean => r.n > 1
  for (const op of OPS) {
    // A function inside an argument, at any depth, is one too.
    for (const args of [[fn], ['n', fn], [{ n: 1 }, 1, fn], [{ by: fn }], ['n', [1, { deep: [fn] }]]]) {
      const e = thrown(() => f.data[op](...args))
      assert.equal(e.code, 'unencodable', `${op} ${args.length}`)
      assert.match(e.message, new RegExp(`${op}\\(\\) given a function`), op)
      assert.match(e.hint, /plain data/, op)
    }
  }
  for (const where of [f, everyRow()]) {
    const root: Any = where === f ? f.data : lens(where as LensHost, [])
    throwsCode(() => root.filter(fn), 'unencodable')
    throwsCode(() => root.limit(10), 'unencodable')
  }
  s.pump()
  assert.deepEqual([s.got.length, s.subs.length], asks, 'nothing was sent')
})

test('C8 an operator over every row on a client that holds no rows on purpose is not-held, naming a served view and f.data.connect(); a lens as its argument is no function (line.2)', async () => {
  const { s, f } = await start()
  const asks = [s.got.length, s.subs.length]
  for (const op of OPS) {
    for (const args of [[], ['n'], ['n', 1], [{ n: 1 }], [f.data[K].n]]) {
      const e = thrown(() => f.data[op](...args))
      assert.equal(e.code, 'not-held', `${op} ${args.length}`)
      assert.match(e.message, new RegExp(`${op}\\(\\) over every row`), op)
      assert.match(e.hint, /served view/, op)
      assert.match(e.hint, /f\.data\.connect\(\)/, op)
    }
  }
  // A whole held by a link is no hold on purpose: still not-held.
  const h = f.data.connect()
  await h.ready
  throwsCode(() => f.data.sum('n'), 'not-held')
  s.pump()
  assert.deepEqual([s.got.length, s.subs.length - 2], asks, 'nothing was sent but the link\'s SUBs')
  // On a row, at depth 1, an operator's name is a method call.
  void f.data[K].filter(1)
  await settle()
  assert.deepEqual([s.last().ask.kind, s.last().ask.call?.method], ['call', 'filter'])
})

test('C8 where every row is held, as in a server\'s handler, an operator with plain data is no-such-method, not built yet (line.2)', () => {
  const root: Any = lens(everyRow(), [])
  for (const op of OPS) {
    const e = thrown(() => root[op]('n', 1))
    assert.equal(e.code, 'no-such-method', op)
    assert.match(e.hint, /not built yet/, op)
  }
})

test('C8 line.1 and line.2 bite switched off', async () => {
  const { f } = await start()
  try {
    switchOff('line.1')
    throwsCode(() => f.data.filter((r: Any) => r.n > 1), 'not-held')
    throwsCode(() => f.data.limit(10), 'not-held')
    assert.ok(offHits() > 0)
    switchOff('line.2')
    throwsCode(() => f.data.sum('n'), 'no-such-method')
    assert.ok(offHits() > 0)
  } finally { switchAllOn() }
})

// Subscriptions against the scripted server (client DESIGN 2.8, "How a subscription ends"): sent
// again elsewhere with their cursors, the numbers a link keeps of them, and each end that stops
// one for good. Each test goes red on the mistake it names.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { AGAIN_MS } from '../src/net.ts'
import { BACKPRESSURE, BAD_CURSOR, END_CODE, EXPIRED, MOVED, REDEPLOYED, RETRY, VIEW_TOO_BIG, codeName } from '../src/codec/code.ts'
import { FeroError } from '../src/error.ts'
import { Writer } from '../src/codec/num.ts'
import { ONE_READ, PARTITION, putDelta, putSnap } from '../src/codec/flow.ts'
import { type LogRecord } from '../src/codec/record.ts'
import { EPOCH_MS, frameOf, groupOfSlot, rejection, settle, settled, type Any, type ServerSub } from './script.ts'
import { K, J, M, slot, NONE, start, go, whole, subOf, seqIn, keeper, change, deltaOn, placeOf, plain } from './reading.ts'

// ---- Sent again ----

test('END retry, backpressure and moved: again after 200 ms, at another member or where moved names; a frame for the old number is dropped (subscribe.10)', async () => {
  for (const code of [RETRY, BACKPRESSURE, MOVED]) {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const h = f.data.connect()
    await h.ready
    const w0 = whole(s, 0)
    s.end(w0.link, { sub: w0.sub.sub, code, where: code === MOVED ? 'c' : null, earliest: null })
    await go(s)
    s.tick(AGAIN_MS - 1)
    await settle()
    assert.equal(s.subs.length, 2, `${code}: not before 200 ms`)
    s.auto.subs = false
    s.tick(1)
    await settle()
    const again = whole(s, 0)
    assert.notEqual(again, w0, String(code))
    if (code === MOVED) assert.equal(again.address, 'c')
    else assert.notEqual(again.address, w0.address, String(code))
    assert.ok(again.sub.cursor.length > 0, `${code}: with its cursor`)
    // A picture for the old number, late: dropped.
    s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: placeOf(s, 0), rows: [{ key: [K], version: { epoch: 0, seq: 9 }, value: 'stale' }] })
    await go(s)
    assert.deepEqual(h.value[K], { n: 1 }, `${code}: an old subscription's picture is not taken`)
    assert.equal(s.faults.length, 0, String(code))
    assert.equal(s.ends.length, 0, `${code}: the server ended it, so the client sends no END`)
  }
})

test('a lost link sends its subscriptions to another member with their cursors, the server\'s positions, after 200 ms (subscribe.18, .20; selection.2)', async () => {
  const { s, f } = await start()
  for (let i = 0; i < 3; i++) s.put({ [K]: { n: i } })
  s.put({ [J]: { n: 0 } })
  const h = f.data.connect()
  await h.ready
  await f.set([K], { n: 9 })
  const w0 = whole(s, 0)
  assert.equal(w0.address, 'a', 'the one member linked when it went')
  s.drop(w0.link)
  await settle()
  // A write to group 0, whose leader is a, links to a again: the server it left is up, and is
  // still not taken, whatever order the session's id gives the members.
  const m = f.set([M], { n: 0 })
  await settle()
  s.tick(AGAIN_MS - 1)
  await settle()
  assert.equal(s.subs.length, 2, 'not before 200 ms')
  s.tick(1)
  await settle()
  const again = whole(s, 0)
  assert.notEqual(again, w0)
  assert.notEqual(again.address, w0.address, 'not the server it left')
  assert.equal(seqIn(again.sub.cursor, slot(K)), 4, 'its slot\'s sequence, the server\'s')
  assert.equal(seqIn(again.sub.cursor, slot(J)), 1)
  assert.ok(again.sub.cursor.every((x) => groupOfSlot(x.slot) === 0), 'its group\'s slots alone')
  assert.equal(again.sub.cursor.length, 2048)
  s.put({ [K]: { n: 10 } })
  await settle()
  assert.deepEqual(h.value[K], { n: 10 }, 'resumed with no picture')
  assert.deepEqual(h.value[M], { n: 0 })
  await m
})

test('a lost link sends again a subscription whose picture had not come (subscribe.18)', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  const h = f.data.connect()
  await settle()
  const w0 = whole(s, 0)
  s.drop(w0.link)
  await settle()
  s.auto.subs = true
  s.tick(AGAIN_MS)
  await settle()
  assert.equal(s.subs.length, 4, 'each group again')
  assert.equal(await settled(h.ready), true)
})

test('a resume may send again the batch that holds its cursor\'s record, as flow does: the record at the cursor is dropped and the rest taken, with no gap (selection.3)', async () => {
  const { s, f } = await start()
  s.overlap = true
  s.put({ [K]: { n: 1 } })
  const k = keeper()
  const h = f.data.connect(k.fn)
  await h.ready
  await settle()
  s.put({ [K]: { n: 2 } })
  await settle()
  const w0 = whole(s, 0)
  s.drop(w0.link)
  await settle()
  s.put({ [J]: { n: 3 } })
  s.tick(AGAIN_MS)
  await settle()
  const again = whole(s, 0)
  assert.equal(seqIn(again.sub.cursor, slot(K)), 2)
  assert.deepEqual(plain(h.value), { [K]: { n: 2 }, [J]: { n: 3 } })
  assert.equal(s.ends.length, 0, 'no gap')
  assert.equal(s.subs.length, 4, 'no SUB again')
  assert.deepEqual(k.got.slice(1).map((x) => x.c.diff.map((e: Any) => e.key)), [[K], [J]], 'the record at the cursor makes no call')
})

test('a subscription sent again takes its first run\'s time step as milliseconds since 1970 (subscribe.41)', async () => {
  const { s, f } = await start()
  const k = keeper()
  const h = f.data.connect(k.fn)
  await h.ready
  await settle()
  s.put({ [K]: { n: 1 } })
  await settle()
  assert.equal(k.got.at(-1)!.c.time, EPOCH_MS)
  const w0 = whole(s, 0)
  s.end(w0.link, { sub: w0.sub.sub, code: RETRY, where: null, earliest: null })
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  s.put({ [K]: { n: 2 } })
  await settle()
  assert.deepEqual(h.value[K], { n: 2 })
  assert.equal(k.got.at(-1)!.c.time, EPOCH_MS + AGAIN_MS, 'the server\'s new subscription starts its time again')
})

// ---- The numbers a link keeps ----

test('after a skipped record\'s fresh-picture SUB, a frame in flight for the number before it is dropped, not taken by the new one (subscribe.10)', async () => {
  const { s, f } = await start()
  const h = f.data.connect()
  await h.ready
  const w0 = whole(s, 0)
  const skipped: LogRecord = { seq: 1, more: NONE, body: { kind: 'skipped', code: 5, bits: 0 }, tail: NONE }
  s.book().seq.set(slot(K), 1)
  s.auto.subs = false
  deltaOn(s, w0, [[slot(K), 1]], [skipped], EPOCH_MS)
  await go(s)
  const fresh = whole(s, 0)
  assert.notEqual(fresh, w0)
  assert.equal(fresh.link, w0.link, 'the same link')
  deltaOn(s, w0, [[slot(J), 1]], [change(J, 1, 'late')])
  await go(s)
  assert.deepEqual([s.faults.length, s.closed.length], [0, 0], 'dropped')
  s.answer(fresh)
  await go(s)
  assert.equal(h.value[J], undefined)
  assert.deepEqual(s.faults, [])
})

test('a link forgets a subscription once it ended: one-time reads, a disconnect and a subscription sent again keep no number past its next; a late frame for a forgotten number is dropped', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  for (let i = 0; i < 20; i++) assert.deepEqual(await f.data[K].get(), { n: 1 })
  assert.equal(s.client.numbered, 0, 'each read ended, its number forgotten')
  const r = subOf(s, ONE_READ, K)
  // A late frame for a forgotten number: dropped, with no fault.
  s.end(r.link, { sub: r.sub.sub, code: END_CODE, where: null, earliest: null })
  await go(s)
  assert.deepEqual([s.faults.length, s.closed.length], [0, 0])
  const h = f.data.connect()
  await h.ready
  assert.equal(s.client.numbered, 2, 'one SUB per group')
  for (let i = 0; i < 6; i++) {
    const w0 = whole(s, 0)
    s.end(w0.link, { sub: w0.sub.sub, code: RETRY, where: null, earliest: null })
    await go(s)
    s.tick(AGAIN_MS)
    await settle()
  }
  assert.ok(s.client.numbered <= 3, `a subscription sent again keeps its number before, no more: ${s.client.numbered}`)
  h.disconnect()
  await settle()
  assert.equal(s.client.numbered, 0, 'the selection ended: its numbers forgotten')
  // A number the link never named is still a fault.
  const link = whole(s, 1).link
  s.end(link, { sub: 99, code: END_CODE, where: null, earliest: null })
  await go(s)
  assert.ok(s.closed.includes(link))
})

test('a stopped subscription leaves its link\'s numbers, and the end of its selection the others\'; a later connect takes only its own (a link keeps no subscription it no longer serves)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  assert.equal(s.client.numbered, 2)
  const w0 = whole(s, 0)
  s.end(w0.link, { sub: w0.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(s)
  assert.equal(s.client.numbered, 0, 'the stopped one is forgotten, and the other group\'s, which its whole ended')
  f.data.connect()
  await settle()
  assert.equal(s.client.numbered, 2, 'a new whole: a number a group')
  // A partition's own subscription too.
  const t = await start()
  const p = t.f.data[K].connect()
  await p.ready
  assert.equal(t.s.client.numbered, 1)
  const ps = subOf(t.s, PARTITION, K)
  t.s.end(ps.link, { sub: ps.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(t.s)
  assert.equal(t.s.client.numbered, 0)
  t.f.data[K].connect()
  await settle()
  assert.equal(t.s.client.numbered, 1)
})

// ---- Stopped, or told no more ----

test('END end, bad-cursor, expired, redeployed and view-too-big stop the subscription with one named fault, and end its links with the code (connect.8)', async () => {
  for (const code of [END_CODE, BAD_CURSOR, EXPIRED, REDEPLOYED, VIEW_TOO_BIG]) {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const h = f.data.connect()
    await h.ready
    const w0 = whole(s, 0)
    s.end(w0.link, { sub: w0.sub.sub, code, where: null, earliest: code === EXPIRED ? [{ slot: slot(K), at: { epoch: 0, seq: 1 } }] : null })
    await go(s)
    s.tick(AGAIN_MS * 5)
    await settle()
    assert.equal(s.subs.length, 2, `${code}: not sent again`)
    assert.equal(s.faults.length, 1, String(code))
    assert.match(String(s.faults[0]), /stopped/)
    assert.equal(s.closed.length, 0, `${code}: the network link stays up`)
    const e = await rejection(h.closed)
    assert.ok(e instanceof FeroError && e.code === codeName(code), `${code}: ${String(e)}`)
  }
})

test('a lost link is never read as expired: a selection and a one-time read go elsewhere and no one is told (subscribe.21)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const h = f.data.connect()
  await h.ready
  const w0 = whole(s, 0)
  s.drop(w0.link)
  await settle()
  s.tick(AGAIN_MS)
  await settle()
  assert.equal(s.faults.length, 0, 'nothing stopped')
  assert.notEqual(whole(s, 0), w0, 'the whole goes again')
  const one = await start()
  one.s.auto.subs = false
  let told: unknown = 'nothing'
  Promise.resolve(one.f.data[K].get()).catch((e: unknown) => { told = e })
  await settle()
  const r = subOf(one.s, ONE_READ, K)
  one.s.drop(r.link)
  await settle()
  one.s.tick(AGAIN_MS)
  await settle()
  assert.equal(told, 'nothing', 'the read is not refused')
  assert.notEqual(subOf(one.s, ONE_READ, K), r, 'it goes again')
})

test('END expired ends the reader: no later frame is taken, it is not sent again, and its caller is told (subscribe.22)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const h = f.data.connect()
  await h.ready
  const w0 = whole(s, 0)
  const at = [{ slot: slot(K), at: { epoch: 0, seq: 1 } }]
  s.end(w0.link, { sub: w0.sub.sub, code: EXPIRED, where: null, earliest: at })
  await go(s)
  deltaOn(s, w0, [[slot(K), 2]], [change(K, 2, { n: 2 })])
  await go(s)
  s.tick(AGAIN_MS * 5)
  await settle()
  assert.deepEqual(s.client.reads.held('orders'), [], 'it read no further: the later DELTA put nothing back')
  assert.equal(s.subs.length, 2, 'not sent again')
  assert.equal(s.faults.length, 1, 'told')
  assert.match(String(s.faults[0]), /END expired/)
  const e = await rejection(h.closed)
  assert.ok(e instanceof FeroError && e.code === 'expired', String(e))
  // A one-time read's caller is told by its refusal.
  const one = await start()
  one.s.auto.subs = false
  const g = one.f.data[K].get()
  let told: unknown = 'nothing'
  Promise.resolve(g).catch((e: unknown) => { told = e })
  await settle()
  const r = subOf(one.s, ONE_READ, K)
  one.s.end(r.link, { sub: r.sub.sub, code: EXPIRED, where: null, earliest: at })
  await go(one.s)
  assert.ok(told instanceof FeroError && told.code === 'expired', String(told))
})

test('a must-understand record: a fresh picture at the same server; one in that picture too stops it with a named fault', async () => {
  const { s, f } = await start()
  const h = f.data.connect()
  await h.ready
  const w0 = whole(s, 0)
  // A skipped record of kind 5, its kind byte made kind 7, which must be understood.
  const w = new Writer(64)
  putDelta(w, { sub: w0.sub.sub, touched: [{ slot: slot(K), at: { epoch: 0, seq: 1 } }], runs: [{ timeStep: 1, records: [{ seq: 1, more: NONE, body: { kind: 'skipped', code: 5, bits: 0 }, tail: NONE }] }] })
  const delta = w.copy()
  assert.equal(delta[delta.length - 2], 5 << 2)
  delta[delta.length - 2] = 7 << 2
  s.deliver(w0.link, frameOf(delta))
  await settle()
  const fresh = whole(s, 0)
  assert.notEqual(fresh, w0)
  assert.equal(fresh.address, w0.address)
  assert.equal(fresh.sub.cursor.length, 0)
  assert.equal(s.closed.length, 0, 'the link stays')
  // Its picture holds a value of a tag past the base set: it stops.
  s.auto.subs = false
  const again = (): ServerSub => whole(s, 0)
  s.end(fresh.link, { sub: fresh.sub.sub, code: RETRY, where: null, earliest: null })
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  const out = new Writer(64)
  putSnap(out, { sub: again().sub.sub, first: true, last: true, place: placeOf(s, 0), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: new Uint8Array([0xab, 0xcd]) }] })
  const snap = out.copy()
  const at = snap.findIndex((b, i) => b === 10 && snap[i + 1] === 2 && snap[i + 2] === 0xab)
  snap[at] = 11
  const subs = s.subs.length
  s.deliver(again().link, frameOf(snap))
  await settle()
  assert.equal(s.subs.length, subs + 1, 'again once, with an empty cursor')
  assert.equal(whole(s, 0).sub.cursor.length, 0)
  s.deliver(whole(s, 0).link, frameOf(snapFor(snap, whole(s, 0).sub.sub)))
  await settle()
  assert.equal(s.subs.length, subs + 1, 'not again')
  assert.ok(s.faults.some((e) => /must understand/.test(String(e))))
  // No code of its own: its link's closed rejects ended.
  const e = await rejection(h.closed)
  assert.ok(e instanceof FeroError && e.code === 'ended', String(e))
})

/** A SNAP's bytes with its sub number set to `n`, below 128. */
const snapFor = (snap: Uint8Array, n: number): Uint8Array => {
  const b = snap.slice()
  // The message head is 6 bytes; the body starts with the sub number, one byte here.
  b[6] = n
  return b
}

test('a version past 2^53 or a number step in a key stops the subscription with a named fault, before anything folds', async () => {
  for (const bad of ['version', 'step', 'picture'] as const) {
    const { s, f } = await start()
    // A partition's link, where a new epoch is no gap, and a whole's.
    s.auto.subs = bad !== 'picture'
    const h = bad === 'version' ? f.data[K].connect() : f.data.connect()
    if (bad !== 'picture') await h.ready
    else await settle()
    const ss = bad === 'version' ? subOf(s, PARTITION, K) : whole(s, 0)
    const lanes = s.client.folds.lanes
    const rec = bad === 'step'
      ? { seq: 1, more: NONE, body: { kind: 'change', numbers: { stream: 1n, number: 1, floor: 0 }, change: { type: 'update', rows: [K], path: [3], at: null, value: 1 } }, tail: NONE } as LogRecord
      : change(K, 1, 1)
    if (bad === 'picture') s.snap(ss.link, { sub: ss.sub.sub, first: true, last: true, place: placeOf(s, 0), rows: [{ key: [K], version: { epoch: 64, seq: 1 }, value: 1 }] })
    else s.delta(ss.link, { sub: ss.sub.sub, touched: [{ slot: slot(K), at: { epoch: bad === 'version' ? 64 : 0, seq: 1 } }], runs: [{ timeStep: 1, records: [rec] }] })
    await go(s)
    assert.equal(s.client.folds.lanes, lanes, bad)
    assert.deepEqual(s.client.reads.held('orders'), [], bad)
    assert.equal(s.faults.length, 1, bad)
    assert.match(String(s.faults[0]), /stopped/, bad)
    assert.equal(s.closed.length, 0, `${bad}: the network link stays`)
    const n = s.subs.length
    s.tick(AGAIN_MS * 3)
    await settle()
    assert.equal(s.subs.length, n, bad)
  }
})

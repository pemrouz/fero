// Subscriptions against the scripted server (client DESIGN 2.8, "How a subscription ends"): sent
// again elsewhere with their cursors, the numbers a link keeps of them, and each end that stops
// one for good. Each test goes red on the mistake it names. Last, C6 (spec/READS.md pick 16): the
// linger, a selection's END sent `linger.ms` after its last link ended, and a hold as a size, the
// rows a closed selection leaves for the next link on it.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { AGAIN_MS } from '../src/net.ts'
import { BACKPRESSURE, BAD_CURSOR, END_CODE, EXPIRED, MOVED, REDEPLOYED, RETRY, VIEW_TOO_BIG, codeName } from '../src/codec/code.ts'
import { FeroError } from '../src/error.ts'
import { offHits, switchAllOn, switchOff } from '../src/rule.ts'
import { Writer } from '../src/codec/num.ts'
import { ONE_READ, PARTITION } from '../src/codec/flow.ts'
import { type LogRecord } from '../src/codec/record.ts'
import { EPOCH_MS, Script, frameOf, groupOfSlot, keyIn, opened, rejection, settle, settled, type Any, type ServerSub } from './script.ts'
import { K, J, M, X, slot, NONE, start, go, whole, subOf, cursorOf, entriesIn, seqIn, keeper, change, deltaOn, placed, placeOf, plain } from './reading.ts'
import { putDelta, putSnap } from './server-half.ts'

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
    assert.ok(placed(again), `${code}: with its cursor`)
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
  assert.deepEqual([again.sub.at, again.sub.cursor], [{ epoch: 0, index: 5, count: 0 }, []], 'its group\'s entry, the server\'s')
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
  assert.deepEqual(again.sub.at, { epoch: 0, index: 2, count: 0 })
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
  putSnap(out, { sub: again().sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), at: s.entryAt(0), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: new Uint8Array([0xab, 0xcd]) }] })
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
    if (bad === 'picture') s.snap(ss.link, { sub: ss.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 64, seq: 1 }, value: 1 }] })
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

// ---- The linger (C6; `share.2`, spec/READS.md pick 16) ----

const isCode = (e: unknown, code: string): boolean => e instanceof FeroError && e.code === code

/** A script and a resource opened with `linger.ms` of `ms`. */
const lingering = async (ms: number): Promise<{ s: Script, f: Any }> => {
  const s = new Script()
  const f: Any = await opened(s, 'orders', { hosts: ['a', 'b', 'c'], linger: { ms } } as Any)
  return { s, f }
}

/** The ENDs the client sent for `sub`. */
const endsOf = (s: Script, sub: ServerSub): number => s.ends.filter((e) => e.link === sub.link && e.end.sub === sub.sub.sub).length

test('C6 a selection\'s END goes linger.ms after its last link ended, by the client\'s ticks, which due() names; its rows go then (share.2)', async () => {
  for (const on of ['row', 'root'] as const) {
    const { s, f } = await lingering(500)
    s.put({ [K]: { n: 1 } })
    const h = on === 'row' ? f.data[K].connect() : f.data.connect()
    await h.ready
    const subs = on === 'row' ? [subOf(s, PARTITION, K)] : [whole(s, 0), whole(s, 1)]
    h.disconnect()
    const at = s.now
    await settle()
    assert.deepEqual(subs.map((x) => endsOf(s, x)), subs.map(() => 0), `${on}: no END at the last disconnect`)
    assert.equal(await h.closed, undefined, `${on}: the link ended at once`)
    s.quiet()
    assert.equal(s.client.due(), at + 500, `${on}: due() names the linger's end`)
    s.tick(at + 499 - s.now)
    await settle()
    assert.deepEqual(subs.map((x) => endsOf(s, x)), subs.map(() => 0), `${on}: none before linger.ms`)
    assert.deepEqual(s.client.reads.held('orders'), [K], `${on}: its rows stay while it lingers`)
    s.tick(1)
    await settle()
    assert.deepEqual(subs.map((x) => endsOf(s, x)), subs.map(() => 1), `${on}: END at linger.ms`)
    assert.deepEqual(s.client.reads.held('orders'), [], `${on}: its rows go with it`)
    assert.equal(s.client.reads.live, 0)
  }
  // A get({ when }) lets go as a link does: the selection lingers (pick 8).
  {
    const { s, f } = await lingering(500)
    s.put({ [K]: { n: 1 } })
    assert.deepEqual(await f.data[K].get({ when: () => true }), { n: 1 })
    await settle()
    const sub = subOf(s, PARTITION, K)
    assert.equal(endsOf(s, sub), 0, 'when: no END as it lets go')
    s.tick(500)
    await settle()
    assert.equal(endsOf(s, sub), 1, 'when: END at linger.ms')
  }
  // linger.ms 0: the END goes at once.
  const { s, f } = await lingering(0)
  const h = f.data[K].connect()
  await h.ready
  h.disconnect()
  await settle()
  assert.equal(endsOf(s, subOf(s, PARTITION, K)), 1)
})

test('C6 a link made inside the linger takes the selection back with no trip; the selection then lingers again from its next last link (share.2)', async () => {
  for (const on of ['row', 'field', 'root'] as const) {
    const { s, f } = await lingering(500)
    s.put({ [K]: { n: 1, m: 2 } })
    const lens = (): Any => (on === 'row' ? f.data[K] : on === 'field' ? f.data[K].m : f.data)
    const h = lens().connect()
    await h.ready
    h.disconnect()
    s.tick(300)
    await settle()
    const [subs, lanes] = [s.subs.length, s.client.folds.lanes]
    let calls = 0
    const g = lens().connect(() => { calls++ })
    assert.equal(await g.ready, g, `${on}: ready with no trip`)
    assert.equal(s.subs.length, subs, `${on}: no SUB`)
    assert.equal(calls, 1, `${on}: its first call, the picture`)
    assert.deepEqual(on === 'root' ? g.value[K] : g.value, on === 'field' ? 2 : { n: 1, m: 2 }, `${on}: the rows it kept`)
    s.tick(500)
    await settle()
    assert.equal(s.ends.length, 0, `${on}: the first linger's END never goes`)
    s.put({ [K]: { n: 1, m: 3 } })
    await settle()
    assert.ok(s.client.folds.lanes > lanes, `${on}: the link is live`)
    g.disconnect()
    s.tick(499)
    await settle()
    assert.equal(s.ends.length, 0, `${on}: a new linger from the last link's end`)
    s.tick(1)
    await settle()
    assert.ok(s.ends.length > 0, `${on}: END at its end`)
  }
})

test('C6 close() ends a lingering selection at once; a stop ends a lingering one at once, and a live one with no linger (share.2)', async () => {
  {
    const { s, f } = await lingering(500)
    const [h, g] = [f.data[K].connect(), f.data[J].connect()]
    await h.ready
    await g.ready
    h.disconnect()
    await settle()
    assert.equal(s.client.reads.live, 2, 'K lingers')
    await f.close()
    await settle()
    assert.equal(s.client.reads.live, 0, 'close(): the lingering and the live end at once')
    const n = s.ends.length
    s.tick(500)
    await settle()
    assert.equal(s.ends.length, n, 'no linger was left to end')
  }
  {
    const { s, f } = await lingering(500)
    const h = f.data[K].connect()
    await h.ready
    h.disconnect()
    await settle()
    assert.equal(s.client.reads.live, 1, 'it lingers')
    const ss = subOf(s, PARTITION, K)
    s.end(ss.link, { sub: ss.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    assert.equal(s.client.reads.live, 0, 'a stop ends a lingering selection at once')
    const n = s.subs.length
    const g = f.data[K].connect()
    await g.ready
    assert.equal(s.subs.length, n + 1, 'a new link after it: a new SUB')
    void g.closed
    const gs = subOf(s, PARTITION, K)
    s.end(gs.link, { sub: gs.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    assert.equal(s.client.reads.live, 0, 'a stop of a live selection: it ends with its links, no linger')
    const m = s.subs.length
    f.data[K].connect()
    await settle()
    assert.equal(s.subs.length, m + 1, 'and a link after it makes a new SUB')
  }
})

test('C6 a lingering selection is not held on purpose: get() never answers from it, a root get() is not-held, and no link watches (share.2)', async () => {
  const { s, f } = await lingering(500)
  s.put({ [K]: { n: 1 } })
  const [h, w] = [f.data[K].connect(), f.data.connect()]
  await h.ready
  await w.ready
  h.disconnect()
  w.disconnect()
  await settle()
  assert.ok(s.client.reads.live > 0, 'they linger')
  assert.equal(s.client.reads.watching(), false, 'no link watches')
  const reads = s.subs.filter((x) => x.sub.selector === ONE_READ).length
  assert.deepEqual(await f.data[K].get(), { n: 1 })
  assert.equal(s.subs.filter((x) => x.sub.selector === ONE_READ).length, reads + 1, 'a row\'s get() makes its trip')
  assert.ok(isCode(await rejection(f.data.get()), 'not-held'), 'a root get(): no whole is held')
})

test('C6 a root get() that waits for the floor is refused not-held as the whole\'s last link ends, at the linger\'s start (share.2)', async () => {
  const { s, f } = await lingering(500)
  s.put({ [K]: { n: 1 } })
  const h = f.data.connect()
  await h.ready
  // A write's answer is past the whole's place: a root get() waits for its DELTA.
  s.auto.deltas = false
  void f.set([K], { n: 2 })
  await settle()
  const g = f.data.get()
  assert.equal(await settled(g), false, 'it waits for the whole to reach the floor')
  h.disconnect()
  await settle()
  assert.ok(isCode(await rejection(g), 'not-held'), 'refused at once: the whole is held on purpose no more')
  assert.ok(s.client.reads.live > 0, 'and it lingers')
})

test('C6 a live partition that reads a lingering whole\'s rows holds its row: get() answers from it with no trip (share.2; selection.4)', async () => {
  const { s, f } = await lingering(500)
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  const h = f.data[K].connect()
  await h.ready
  assert.equal(s.subs.filter((x) => x.sub.selector === PARTITION).length, 0, 'the partition reads the whole\'s rows')
  w.disconnect()
  await settle()
  assert.equal(s.client.reads.live, 2, 'the whole lingers')
  const reads = s.subs.filter((x) => x.sub.selector === ONE_READ).length
  assert.deepEqual(await f.data[K].get(), { n: 1 })
  assert.equal(s.subs.filter((x) => x.sub.selector === ONE_READ).length, reads, 'no trip')
})

/** The script's last batch goes, as a `DELTA`, to each subscription still live: a fresh one's picture holds it already. */
const deliverLast = async (s: Script): Promise<void> => {
  const batch = s.book().batches.at(-1)
  assert.ok(batch !== undefined)
  for (const ss of s.subs) if (ss.live && !ss.ended) s.deltaOf(ss, [batch])
  await go(s)
}

test('C6 a write under a lingering selection is told done only once the selection has its version, as under a live one, and a link made inside the linger after its answer shows it (share.2; subscribe.25)', async () => {
  for (const on of ['row', 'root'] as const) {
    const { s, f } = await lingering(500)
    s.put({ [K]: { n: 1 } })
    const lens = (): Any => (on === 'row' ? f.data[K] : f.data)
    const h = lens().connect()
    await h.ready
    h.disconnect()
    await settle()
    s.auto.deltas = false
    const w = f.set([K], { n: 2 })
    await settle()
    assert.ok(s.kind('write').at(-1)!.answered, `${on}: its done came`)
    assert.equal(await settled(w), false, `${on}: it waits for the lingering selection`)
    // Taken back, it shows no row older than its write's place, which this process has seen: the
    // whole waits for its DELTA, the partition takes a fresh picture.
    const subs = s.subs.length
    const got = keeper()
    lens().connect(got.fn)
    await go(s)
    if (on === 'root') assert.deepEqual(got.got, [], 'root: the link taken back waits for the DELTA')
    else assert.deepEqual(s.subs.slice(subs).map((x) => x.sub.cursor.length), [0], 'row: one SUB, for a fresh picture')
    await deliverLast(s)
    assert.equal(await settled(w), true, `${on}: the selection has its version`)
    assert.deepEqual(got.got.map((x) => (on === 'row' ? x.v : (x.v as Any)[K])), [{ n: 2 }], `${on}: the first call shows the write`)
  }
})

test('C6 a write that waits for its selection waits on through the selection\'s last disconnect, as it lingers; a link made then shows the write (share.2; subscribe.25)', async () => {
  for (const on of ['row', 'root'] as const) {
    const { s, f } = await lingering(500)
    s.put({ [K]: { n: 1 } })
    const lens = (): Any => (on === 'row' ? f.data[K] : f.data)
    const h = lens().connect()
    await h.ready
    s.auto.deltas = false
    const w = f.set([K], { n: 2 })
    await settle()
    assert.equal(await settled(w), false, `${on}: it waits for the live selection`)
    h.disconnect()
    await settle()
    assert.equal(await settled(w), false, `${on}: it waits on as the selection lingers`)
    const got = keeper()
    lens().connect(got.fn)
    await go(s)
    await deliverLast(s)
    assert.equal(await settled(w), true, `${on}: the selection has its version`)
    assert.deepEqual(got.got.map((x) => (on === 'row' ? x.v : (x.v as Any)[K])), [{ n: 2 }], `${on}: the first call shows the write`)
  }
})

/** A row key of another partition in `K`'s slot. */
const MATE = Array.from({ length: 200_000 }, (_, i) => `m${i}`).find((k) => slot(k) === slot(K)) as string

test('C6 a lingering partition whose link is lost, taken back behind the floor, goes again to another member with its cursor and takes a fresh picture there, whichever row of its slot set the floor (share.2; subscribe.18, .20, .25)', async () => {
  for (const wrote of [K, MATE]) {
    const { s, f } = await lingering(500)
    s.put({ [K]: { n: 1 } })
    const h = f.data[K].connect()
    await h.ready
    h.disconnect()
    await settle()
    const p0 = subOf(s, PARTITION, K)
    s.auto.deltas = false
    const w = f.set([wrote], { n: 2 })
    await settle()
    s.drop(p0.link)
    await settle()
    const got = keeper()
    f.data[K].connect(got.fn)
    await go(s)
    assert.equal(got.got.length, 0, `${wrote}: behind the floor, the link waits`)
    const before = s.subs.length
    // Drain by drain: both `SUB`s go in one. Were the link lost between them, the next `SUB` would
    // go with no cursor.
    s.now += AGAIN_MS
    s.client.tick(s.now)
    for (let i = 0; i < 5 && s.subs.length === before; i++) s.turn()
    assert.equal(s.subs.length - before, 2, `${wrote}: both in one drain`)
    await go(s)
    const [again, fresh, ...more] = s.subs.slice(before)
    assert.ok(again !== undefined && fresh !== undefined && more.length === 0, `${wrote}: two SUBs`)
    assert.notEqual(again.address, p0.address, `${wrote}: not the server whose link it lost`)
    assert.ok(again.sub.cursor.length > 0, `${wrote}: with its cursor: its places stay`)
    assert.deepEqual([fresh.address, fresh.sub.cursor.length, endsOf(s, again)], [again.address, 0, 1], `${wrote}: then a fresh picture there`)
    assert.equal(await settled(w), true, `${wrote}: the write is told done`)
    assert.deepEqual(got.got.map((x) => x.v), [{ n: wrote === K ? 2 : 1 }], `${wrote}: the first call shows the row as of the floor`)
  }
})

// ---- A hold as a size (C6; `share.3`, spec/READS.md pick 17) ----

/** A link made on `lens`, its first call in, then ended: what it leaves behind is what the hold keeps. */
const visited = async (lens: Any): Promise<void> => {
  const h = lens.connect()
  await h.ready
  h.disconnect()
  await settle()
}
/** A row of about `kb` KB. */
const wide = (kb: number): string => 'x'.repeat(kb * 1024)

test('C6 under a hold as a size a closed selection\'s rows stay with their place: a new link on it is ready with them at once, and its SUB sends that place, from which the server resumes with what came since (share.3)', async () => {
  for (const on of ['row', 'field', 'root'] as const) {
    const { s, f } = await start('1MB')
    s.put({ [K]: { n: 1, m: 2 }, [J]: { n: 5 } })
    s.put({ [X]: { n: 9 } })
    const lens = on === 'row' ? f.data[K] : on === 'field' ? f.data[K].n : f.data
    const [first, second, third] = on === 'row' ? [{ n: 1, m: 2 }, { n: 7, m: 2 }, { n: 8 }] : on === 'field' ? [1, 7, 8]
      : [{ [K]: { n: 1, m: 2 }, [J]: { n: 5 }, [X]: { n: 9 } }, { [K]: { n: 7, m: 2 }, [X]: { n: 9 } }, { [K]: { n: 8 }, [X]: { n: 9 } }]
    const old = lens.connect()
    await old.ready
    old.disconnect()
    await settle()
    assert.deepEqual([s.live().length, s.client.reads.held('orders')], [0, []], `${on}: its END went, and no selection holds its rows`)
    s.commit([{ type: 'update', rows: [K], path: ['n'], at: null, value: 7 }, { type: 'remove', rows: [J], path: [], at: null, value: undefined }])
    const { fn, got } = keeper()
    const n = s.subs.length
    s.auto.subs = false
    const h = lens.connect(fn)
    await h.ready
    assert.deepEqual(got.map((x) => [x.v, x.c.first]), [[first, true]], `${on}: the rows it kept are its picture`)
    const subs = s.subs.slice(n)
    assert.deepEqual(subs.map((x) => x.sub.group), on === 'root' ? [0, 1] : [0], `${on}: its SUBs go all the same`)
    const { cursor, at } = (subs[0] as ServerSub).sub
    assert.deepEqual([seqIn(cursor, slot(K)), at?.index], on === 'root' ? [undefined, 1] : [1, undefined], `${on}: with the place the rows were good at`)
    s.auto.subs = true
    for (const x of subs) s.answer(x)
    await go(s)
    assert.deepEqual(got.map((x) => x.v), [first, second], `${on}: then what came since, one change`)
    assert.equal(s.client.folds.parts, on === 'root' ? 2 : 1, `${on}: and no picture`)
    s.put({ [K]: { n: 8 } })
    await settle()
    assert.deepEqual(got.at(-1)?.v, third, `${on}: the link is live`)
    assert.equal(on === 'root' ? entriesIn(old.cursor)[0] : seqIn(cursorOf(old.cursor).place, slot(K)), 1, `${on}: the ended link's cursor stays where it ended`)
    // With nothing new since, the server sends nothing: ready all the same.
    h.disconnect()
    await settle()
    const g = lens.connect()
    await g.ready
    assert.deepEqual(plain(g.value), third, `${on}: again, with nothing new`)
    assert.equal(s.client.folds.parts, on === 'root' ? 2 : 1)
    g.disconnect()
  }
})

test('C6 no read is served from the rows a size keeps: get() makes its trip, get({ when }) tests what the server has, a root get() is not-held (share.3)', async () => {
  const { s, f } = await start('1MB')
  s.put({ [K]: { n: 1 }, [J]: { n: 1 } })
  await visited(f.data[K])
  await visited(f.data[J])
  await visited(f.data)
  s.put({ [K]: { n: 2 } })
  s.put({ [J]: { n: 2 } })
  const n = s.subs.length
  assert.deepEqual(await f.data[K].get(), { n: 2 }, 'the row as the server has it')
  assert.deepEqual(s.subs.slice(n).map((x) => x.sub.selector), [ONE_READ])
  assert.ok(isCode(await rejection(f.data.get()), 'not-held'))
  const seen: unknown[] = []
  assert.deepEqual(await f.data[J].get({ when: (v: unknown) => { seen.push(plain(v)); return true } }), { n: 2 })
  assert.deepEqual(seen, [{ n: 2 }], 'the test never sees the kept row')
  assert.equal(seqIn(subOf(s, PARTITION, J).sub.cursor, slot(J)), 1, 'its SUB resumes from the kept row')
})

test('C6 a get() beside a new link on kept rows is not older than one with no link: the link shows them at once, a row\'s get() makes its trip and a root\'s waits for each group\'s word, and from the word on both answer here (share.3; V5-116)', async () => {
  for (const on of ['row', 'root'] as const) {
    for (const news of [true, false]) {
      const { s, f } = await start('1MB')
      const what = `${on}, ${news ? 'with news' : 'with none'}`
      s.put({ [K]: { n: 1 }, [J]: { n: 1 } })
      s.put({ [X]: { n: 1 } })
      const lens = on === 'row' ? f.data[K] : f.data
      await visited(lens)
      if (news) s.put({ [K]: { n: 2 } })
      const [old, now] = [1, news ? 2 : 1].map((n) => (on === 'row' ? { n } : { [K]: { n }, [J]: { n: 1 }, [X]: { n: 1 } }))
      const n = s.subs.length
      s.auto.subs = false
      const h = lens.connect()
      await h.ready
      assert.deepEqual(plain(h.value), old, `${what}: the link shows the kept rows at once`)
      const links = s.subs.slice(n)
      assert.deepEqual(links.map((x) => x.sub.word), on === 'row' ? [true] : [true, true], `${what}: its SUBs ask for the word`)
      const read = lens.get()
      await go(s)
      const trips = s.subs.slice(n).filter((x) => x.sub.selector === ONE_READ)
      assert.equal(trips.length, on === 'row' ? 1 : 0, what)
      assert.equal(await settled(read), false, `${what}: no answer from the kept rows`)
      for (const x of trips) s.answer(x)
      for (const [i, x] of links.entries()) {
        if (on === 'root') assert.equal(await settled(read), false, `${what}: with ${i} of 2 words in`)
        s.answer(x)
        await go(s)
      }
      assert.deepEqual(plain(await read), now, `${what}: what the server has`)
      const m = s.subs.length
      assert.deepEqual(plain(await lens.get()), now, `${what}: from the word on`)
      assert.equal(s.subs.length, m, `${what}: with no trip`)
      assert.equal(s.client.folds.parts, on === 'row' ? 2 : 2, `${what}: and no picture but the first and a read's`)
    }
  }
})

test('C6 a link on kept rows whose server is lost before its word asks the next one for it (share.3; subscribe.20)', async () => {
  const { s, f } = await start('1MB')
  s.put({ [K]: { n: 1 } })
  await visited(f.data[K])
  s.auto.subs = false
  const h = f.data[K].connect()
  await h.ready
  const first = subOf(s, PARTITION, K)
  s.drop(first.link)
  s.tick(AGAIN_MS)
  await go(s)
  const next = subOf(s, PARTITION, K)
  assert.notEqual(next, first)
  assert.deepEqual([next.sub.word, seqIn(next.sub.cursor, slot(K))], [true, 1])
  s.auto.subs = true
  assert.deepEqual(await f.data[K].get(), { n: 1 })
  s.answer(next)
  await go(s)
  const n = s.subs.length
  assert.deepEqual(await f.data[K].get(), { n: 1 })
  assert.equal(s.subs.length, n, 'from the word on, with no trip')
})

test('C6 a size keeps the rows whose last link ended last: past it the least recently used go first, by data\'s bytes; one past the size alone is not kept and pushes none out (share.3)', async () => {
  const { s, f } = await start('1MB')
  const [A, B, C, D, E] = [0, 1, 2, 3, 4].map((i) => keyIn(0, 10 + i)) as [string, string, string, string, string]
  for (const k of [A, B, C, D]) s.put({ [k]: { t: wide(300) } })
  s.put({ [E]: { t: wide(1024) } })
  /** Whether a link on `k` is ready before its SUB goes: its rows were kept. It takes them, and leaves them again. */
  const kept = async (k: string): Promise<boolean> => {
    s.auto.subs = false
    const h = f.data[k].connect()
    const was = await settled(h.ready)
    s.auto.subs = true
    s.answer(subOf(s, PARTITION, k))
    await go(s)
    await h.ready
    h.disconnect()
    await settle()
    return was
  }
  // A small row live beside them: each row counts as itself, not as the store's average.
  const small = f.data[J].connect()
  s.put({ [J]: 1 })
  await small.ready
  for (const k of [A, B, C]) await visited(f.data[k])
  // Used again, A is the last used.
  assert.equal(await kept(A), true, 'three fit')
  await visited(f.data[D])
  await visited(f.data[E])
  assert.equal(await kept(E), false, 'one past the size alone')
  assert.deepEqual([await kept(C), await kept(A), await kept(D)], [true, true, true], 'the last used stay, and the one past the size pushed none out')
  assert.equal(await kept(B), false, 'the least recently used went')
  // B's row, back, pushed C's out, the least recently used now.
  assert.deepEqual([await kept(A), await kept(D), await kept(B)], [true, true, true])
  assert.equal(await kept(C), false)
  // An absent row leaves nothing to keep.
  await visited(f.data[keyIn(0, 30)])
  assert.equal(await kept(keyIn(0, 30)), false)
})

test('C6 a kept whole\'s rows count as data counts its store: 1,000 rows past the size are not kept, and fewer are (share.3)', async () => {
  for (const [n, there] of [[1000, true], [6000, false]] as const) {
    const { s, f } = await start('1MB')
    const rows: Record<string, unknown> = {}
    for (let i = 0; i < n; i++) rows[`r${i}`] = { a: i, t: 'some words' }
    for (const g of [0, 1]) s.put(Object.fromEntries(Object.entries(rows).filter(([k]) => groupOfSlot(slot(k)) === g)))
    await visited(f.data)
    s.auto.subs = false
    const h = f.data.connect()
    assert.equal(await settled(h.ready), there, `${n} rows`)
    if (there) assert.deepEqual(plain(h.value), rows)
  }
})

test('C6 a resume the server cannot give, its place below the ring, brings a picture: it goes into the kept rows as one change (share.3)', async () => {
  for (const on of ['row', 'root'] as const) {
    const { s, f } = await start('1MB')
    s.put({ [K]: { n: 1 }, [J]: { n: 1 }, [M]: { n: 1 } })
    const lens = on === 'row' ? f.data[K] : f.data
    await visited(lens)
    s.put({ [K]: { n: 2 }, [J]: undefined })
    s.auto.subs = false
    const { fn, got } = keeper()
    const h = lens.connect(fn)
    await h.ready
    for (const x of s.live()) {
      assert.ok(placed(x))
      s.pictureOf(x)
      x.live = true
    }
    await go(s)
    assert.deepEqual(got.map((x) => x.v), on === 'row' ? [{ n: 1 }, { n: 2 }] : [{ [K]: { n: 1 }, [J]: { n: 1 }, [M]: { n: 1 } }, { [K]: { n: 2 }, [M]: { n: 1 } }])
    assert.deepEqual(got[1]?.c.diff.map((e: Any) => [e.key, e.type]).sort(), (on === 'row' ? [[K, 'update']] : [[K, 'update'], [J, 'remove']]).sort(), `${on}: a change a row that moved`)
    s.put({ [K]: { n: 3 } })
    await settle()
    assert.deepEqual(plain(on === 'row' ? h.value : h.value[K]), { n: 3 })
  }
})

test('C6 kept rows behind the floor show no row older than one seen here: a partition takes a fresh picture, a whole is ready once its DELTAs reach the floor (share.3; positions.2)', async () => {
  for (const on of ['row', 'root'] as const) {
    const { s, f } = await start('1MB')
    s.put({ [K]: { n: 1 } })
    const lens = on === 'row' ? f.data[K] : f.data
    await visited(lens)
    await f.set([K], { n: 2 })
    s.auto.subs = false
    const { fn, got } = keeper()
    const h = lens.connect(fn)
    assert.equal(await settled(h.ready), false, `${on}: not ready with a row behind the write`)
    const subs = s.live()
    assert.deepEqual(subs.map(placed), on === 'row' ? [false] : [true, true], on)
    for (const x of subs) s.answer(x)
    await go(s)
    await h.ready
    assert.deepEqual(got.map((x) => x.v), [on === 'row' ? { n: 2 } : { [K]: { n: 2 } }], `${on}: its first call shows the write`)
  }
})

test('C6 a whole taken back beside its partitions: one with its own SUB keeps the row it is ahead with, past its own end too, and one still waiting reads the whole\'s (share.3; selection.4)', async () => {
  const { s, f } = await start('1MB')
  s.put({ [K]: { n: 1 }, [J]: { n: 1 }, [M]: { n: 1 } })
  await visited(f.data)
  const k = f.data[K].connect()
  await k.ready
  s.put({ [K]: { n: 2 } })
  await settle()
  s.auto.subs = false
  const m = f.data[M].connect()
  assert.equal(await settled(m.ready), false, 'M waits for its picture')
  const { fn, got } = keeper()
  const h = f.data.connect(fn)
  assert.equal(await settled(h.ready), false, 'the whole is behind what K saw')
  assert.equal(await settled(m.ready), true, 'M reads the whole\'s rows')
  assert.deepEqual([plain(m.value), plain(k.value)], [{ n: 1 }, { n: 2 }], 'and K keeps its newer row')
  k.disconnect()
  await settle()
  for (const g of [0, 1]) s.answer(whole(s, g))
  await go(s)
  await h.ready
  assert.deepEqual(got.map((x) => x.v), [{ [K]: { n: 2 }, [J]: { n: 1 }, [M]: { n: 1 } }])
  assert.equal(s.client.folds.parts, 3, 'two pictures of the whole and one of K: M\'s never came')
})

test('C6 a whole taken back leaves a row that a partition shows the object it is, at the same version (share.3; data-store.5, state-rule.1)', async () => {
  const { s, f } = await start('1MB')
  s.put({ [K]: { n: 1, tags: ['x'] }, [J]: { n: 1 } })
  await visited(f.data)
  const row = keeper()
  const k = f.data[K].connect(row.fn)
  const tags = keeper()
  await f.data[K].tags.connect(tags.fn).ready
  const gave = k.value
  await f.data.connect().ready
  assert.equal(k.value, gave)
  s.commit([{ type: 'update', rows: [K], path: ['n'], at: null, value: 2 }])
  await settle()
  assert.equal(row.got[1]!.c.diff[0].prev, gave, 'prev is the row its link gave')
  assert.equal(tags.got.length, 1, 'a write beside a field does not call its link')
})

test('C6 a whole taken back over a partition that waits behind the floor leaves the partition its newer row (share.3; selection.4)', async () => {
  const s = new Script()
  const f: Any = await opened(s, 'orders', { hosts: ['a', 'b', 'c'], linger: { ms: 100 }, hold: '1MB' } as Any)
  s.put({ [K]: { n: 1 }, [MATE]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  const p = f.data[K].connect()
  await p.ready
  w.disconnect()
  await settle()
  s.tick(100)
  await settle()
  // K's own SUB takes a record the kept whole lacks; then it lingers, and a write to another row of its slot raises the floor.
  s.put({ [K]: { n: 2 } })
  await settle()
  p.disconnect()
  await settle()
  await f.set([MATE], { n: 2 })
  s.auto.subs = false
  const q = f.data[K].connect()
  assert.equal(await settled(q.ready), false, 'behind the floor, it waits for a fresh picture')
  const h = f.data.connect()
  await settle()
  // The whole's servers answer first, with what came past the place its rows were good at.
  for (const g of [0, 1]) s.answer(whole(s, g))
  await go(s)
  await h.ready
  assert.deepEqual([plain(h.value), plain(q.value), await f.data[K].get()], [{ [K]: { n: 2 }, [MATE]: { n: 2 } }, { n: 2 }, { n: 2 }])
})

test('C6 a partition that read a whole\'s rows leaves its row with the whole\'s place (share.3; selection.4)', async () => {
  const { s, f } = await start('1MB')
  s.put({ [K]: { n: 1 } })
  const h = f.data.connect()
  await h.ready
  const k = f.data[K].connect()
  await k.ready
  s.put({ [K]: { n: 2 } })
  await settle()
  k.disconnect()
  s.put({ [K]: { n: 3 } })
  await settle()
  h.disconnect()
  await settle()
  s.auto.subs = false
  const g = f.data[K].connect()
  assert.equal(await settled(g.ready), false, 'behind what the whole saw since')
  assert.deepEqual(subOf(s, PARTITION, K).sub.cursor, [])
  s.answer(subOf(s, PARTITION, K))
  await go(s)
  g.disconnect()
  await settle()
  const w = f.data.connect()
  await w.ready
  const j = f.data[K].connect()
  await j.ready
  j.disconnect()
  w.disconnect()
  await settle()
  const i = f.data[K].connect()
  assert.equal(await settled(i.ready), true, 'at the whole\'s place, the floor')
  assert.deepEqual([plain(i.value), seqIn(subOf(s, PARTITION, K).sub.cursor, slot(K))], [{ n: 3 }, 3])
})

test('C6 close() and a stop keep nothing; with several opens the largest size of those open counts, and falls at its close (share.3)', async () => {
  /** Whether a new link on `k` finds its row kept. */
  const kept = async (s: Script, f: Any, k: string): Promise<boolean> => {
    s.auto.subs = false
    const h = f.data[k].connect()
    const was = await settled(h.ready)
    h.disconnect()
    await settle()
    s.auto.subs = true
    return was
  }
  // A stop: the rows are of a subscription that ended for good.
  {
    const { s, f } = await start('1MB')
    s.put({ [K]: { n: 1 } })
    const h = f.data[K].connect()
    await h.ready
    const x = subOf(s, PARTITION, K)
    x.ended = true
    s.end(x.link, { sub: x.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    await rejection(h.closed)
    assert.equal(await kept(s, f, K), false, 'a stop')
  }
  // The last close(): a later open starts again.
  {
    const { s, f } = await start('1MB')
    s.put({ [K]: { n: 1 } })
    await visited(f.data[K])
    await f.close()
    const g: Any = await opened(s, 'orders', { hosts: ['a'], linger: { ms: 0 }, hold: '1MB' } as Any)
    assert.equal(await kept(s, g, K), false, 'close()')
  }
  // No size, nothing kept; a second open's size keeps the rows of every handle's links.
  const s = new Script()
  const f: Any = await opened(s)
  s.put({ [K]: { t: wide(900) }, [J]: { t: wide(900) } })
  await visited(f.data[K])
  assert.equal(await kept(s, f, K), false, 'no size')
  const small: Any = await opened(s, 'orders', { hosts: ['a'], hold: '1MB' } as Any)
  const large: Any = await opened(s, 'orders', { hosts: ['a'], hold: '2MB' } as Any)
  await visited(f.data[J])
  await visited(f.data[K])
  assert.deepEqual([await kept(s, f, J), await kept(s, f, K)], [true, true], 'the larger size keeps both')
  await large.close()
  s.auto.subs = false
  const [j, k] = [f.data[J].connect(), f.data[K].connect()]
  assert.deepEqual([await settled(j.ready), await settled(k.ready)], [false, true], 'at the larger\'s close the least recently used went')
  k.disconnect()
  await settle()
  await small.close()
  assert.equal(await kept(s, f, K), false, 'with no size left, nothing is kept')
})

test('C6 share.2 bites switched off: the END goes at the last disconnect', async () => {
  try {
    switchOff('share.2')
    const { s, f } = await lingering(500)
    const h = f.data[K].connect()
    await h.ready
    h.disconnect()
    await settle()
    assert.equal(endsOf(s, subOf(s, PARTITION, K)), 1, 'off: at once')
    assert.ok(offHits() > 0)
  } finally { switchAllOn() }
})

test('C6 share.3 bites switched off: no row is kept', async () => {
  try {
    switchOff('share.3')
    const { s, f } = await start('1MB')
    s.put({ [K]: { n: 1 } })
    await visited(f.data[K])
    s.auto.subs = false
    const h = f.data[K].connect()
    assert.equal(await settled(h.ready), false)
    assert.deepEqual(subOf(s, PARTITION, K).sub.cursor, [])
    assert.ok(offHits() > 0)
  } finally { switchAllOn() }
})

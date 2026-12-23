// DELTAs against the scripted server (client DESIGN 2.8, "A DELTA"): each record next, dropped or
// past a gap, the kinds that fold nothing, a partition's skips, an expiry, and each frame that
// closes the link. Each test goes red on the mistake it names.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { AGAIN_MS } from '../src/net.ts'
import { END_CODE } from '../src/codec/code.ts'
import { PARTITION } from '../src/codec/flow.ts'
import { type LogRecord, MARK_STREAM } from '../src/codec/record.ts'
import { EPOCH_MS, settle } from './script.ts'
import { type Any, K, J, X, slot, NONE, start, go, whole, subOf, cursorOf, seqIn, keeper, change, deltaOn } from './reading.ts'

// ---- The cursor ----


test('the cursor: each slot takes the picture\'s place and moves with each record taken, as the server\'s positions (subscribe.13, .16)', async () => {
  const { s, f } = await start()
  for (let i = 0; i < 3; i++) s.put({ [K]: { n: i } })
  s.put({ [X]: { n: 0 } })
  const h = f.data.connect()
  await h.ready
  const c = cursorOf(h.cursor)
  assert.equal(c.slots.length, 4096, 'every slot')
  assert.deepEqual([seqIn(c.slots, slot(K)), seqIn(c.slots, slot(X)), seqIn(c.slots, slot(J))], [3, 1, 0])
  assert.deepEqual([...c.resource], [...s.idOf('orders')])
  await f.set([K], { n: 9 })
  assert.equal(seqIn(cursorOf(h.cursor).slots, slot(K)), 4)
  assert.equal(s.ends.length, 0, 'no gap')
  assert.equal(s.subs.length, 2, 'CL3: no SUB again')
})


test('kinds 1 and 2 move the cursor only, with no lane() call; a marked change folds as any change', async () => {
  const { s, f } = await start()
  const h = f.data.connect()
  await h.ready
  const w0 = whole(s, 0)
  const lanes = s.client.folds.lanes
  const outcome: LogRecord = { seq: 1, more: NONE, body: { kind: 'outcome', numbers: { stream: 1n, number: 1, floor: 0 }, rows: [K], outcome: { kind: 'nothing' } }, tail: NONE }
  const mark: LogRecord = { seq: 1, more: NONE, body: { kind: 'mark', numbers: { mark: true, stream: MARK_STREAM | 5n, number: 255n, floor: 0n }, slot: slot(J) }, tail: NONE }
  deltaOn(s, w0, [[slot(K), 1], [slot(J), 1]], [outcome, mark], EPOCH_MS)
  await go(s)
  assert.equal(s.client.folds.lanes, lanes, 'a run of kinds 1 and 2 alone makes no call')
  const c = cursorOf(h.cursor)
  assert.deepEqual([seqIn(c.slots, slot(K)), seqIn(c.slots, slot(J))], [1, 1])
  const marked: LogRecord = { seq: 2, more: NONE, body: { kind: 'change', numbers: { mark: true, stream: MARK_STREAM | 5n, number: 512n, floor: 0n }, change: { type: 'update', rows: [K], path: [], at: null, value: 7 } }, tail: NONE }
  deltaOn(s, w0, [[slot(K), 2]], [marked])
  await go(s)
  assert.equal(h.value[K], 7)
  assert.equal(s.ends.length, 0)
  assert.equal(s.faults.length, 0)
})


test('a skipped record: on a whole link a fresh picture at once, at the same server; on a partition\'s link its cursor moves', async () => {
  const { s, f } = await start()
  const h = f.data.connect()
  await h.ready
  const w0 = whole(s, 0)
  const skipped: LogRecord = { seq: 1, more: NONE, body: { kind: 'skipped', code: 5, bits: 0 }, tail: new Uint8Array([1, 2]) }
  // The server holds the record it sends, so its fresh picture's place is past it.
  s.book().seq.set(slot(K), 1)
  deltaOn(s, w0, [[slot(K), 1]], [skipped], EPOCH_MS)
  await go(s)
  const again = whole(s, 0)
  assert.notEqual(again, w0)
  assert.equal(again.address, w0.address)
  assert.equal(again.sub.cursor.length, 0, 'a fresh picture')
  assert.equal(s.ends.length, 1)
  // A partition's link: the slot is the partition's.
  const t = await start()
  const p = t.f.data[K].connect()
  await p.ready
  const ps = subOf(t.s, PARTITION, K)
  deltaOn(t.s, ps, [[slot(K), 3]], [{ ...skipped, seq: 3 }], EPOCH_MS)
  await go(t.s)
  assert.equal(seqIn(cursorOf(p.cursor).slots, slot(K)), 3)
  assert.equal(t.s.ends.length, 0)
})


test('a record at or below its slot\'s cursor is dropped (selection.3)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [K]: { n: 2 } })
  const k = keeper()
  const h = f.data.connect(k.fn)
  await h.ready
  await settle()
  s.deltaOf(whole(s, 0), [s.book().batches[0]!])
  await go(s)
  assert.deepEqual(h.value[K], { n: 2 })
  assert.equal(k.got.length, 1, 'no call')
  assert.equal(s.ends.length, 0)
})


test('on a partition\'s link a record at or below its cursor is dropped too, the value it carries not shown (selection.3)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [K]: { n: 2 } })
  const k = keeper()
  const p = f.data[K].connect(k.fn)
  await p.ready
  await settle()
  const ps = subOf(s, PARTITION, K)
  deltaOn(s, ps, [[slot(K), 2]], [change(K, 1, 'old'), change(K, 2, 'old too')], EPOCH_MS)
  await go(s)
  assert.deepEqual(p.value, { n: 2 })
  assert.equal(k.got.length, 1, 'no call')
  assert.deepEqual([s.ends.length, s.faults.length], [0, 0])
})


test('on a partition\'s link records skip sequences: one up to the listed sequence is taken and the cursor moves to it; past it, a bare mark, or another key closes the link', async () => {
  const { s, f } = await start()
  const p = f.data[K].connect()
  await p.ready
  const ps = subOf(s, PARTITION, K)
  deltaOn(s, ps, [[slot(K), 7]], [change(K, 5, 'five')], EPOCH_MS)
  await go(s)
  assert.equal(p.value, 'five')
  assert.equal(seqIn(cursorOf(p.cursor).slots, slot(K)), 7, 'the listed sequence, the other partitions\' records counted')
  assert.equal(s.ends.length, 0)
  for (const bad of ['past', 'mark', 'key'] as const) {
    const t = await start()
    const q = t.f.data[K].connect()
    await q.ready
    const qs = subOf(t.s, PARTITION, K)
    const rec = bad === 'past' ? change(K, 9, 1)
      : bad === 'mark' ? { seq: 2, more: NONE, body: { kind: 'mark', numbers: { mark: true, stream: MARK_STREAM | 5n, number: 255n, floor: 0n }, slot: slot(K) }, tail: NONE } as LogRecord
        : change(J, 2, 1)
    deltaOn(t.s, qs, [[slot(K), 3]], [rec], EPOCH_MS)
    await go(t.s)
    assert.ok(t.s.closed.includes(qs.link), bad)
  }
})

// ---- A gap, and a frame that cannot be ----


test('a record past the next is a gap: END, and SUB again from the cursor, the record not taken (subscribe.14)', async () => {
  const { s, f } = await start()
  const h = f.data.connect()
  await h.ready
  s.auto.deltas = false
  s.put({ [K]: { n: 1 } })
  const b2 = s.put({ [K]: { n: 2 } })
  const w0 = whole(s, 0)
  s.deltaOf(w0, [b2])
  await go(s)
  assert.equal(h.value[K], undefined, 'not taken')
  assert.deepEqual(s.ends.map((e) => [e.link, e.end.sub, e.end.code]), [[w0.link, w0.sub.sub, END_CODE]])
  s.tick(AGAIN_MS)
  await settle()
  const again = whole(s, 0)
  assert.notEqual(again, w0)
  assert.equal(seqIn(again.sub.cursor, slot(K)), 0)
})


test('after a DELTA, a listed slot whose cursor is behind is a gap', async () => {
  const { s, f } = await start()
  const h = f.data.connect()
  await h.ready
  const w0 = whole(s, 0)
  deltaOn(s, w0, [[slot(K), 1], [slot(J), 4]], [change(K, 1, 1)], EPOCH_MS)
  await go(s)
  assert.equal(s.ends.length, 1)
  assert.deepEqual(h.value[K], 1, 'the record before it was taken')
})


test('a DELTA before its picture, a record of a slot it does not list or of another group, and a frame for a number the link never named close the link', async () => {
  for (const bad of ['early', 'unlisted', 'group', 'number'] as const) {
    const { s, f } = await start()
    s.auto.subs = bad === 'early' ? false : true
    const h = f.data.connect()
    if (bad !== 'early') await h.ready
    else await settle()
    const w0 = whole(s, 0)
    if (bad === 'early') deltaOn(s, w0, [[slot(K), 1]], [change(K, 1, 1)])
    if (bad === 'unlisted') deltaOn(s, w0, [[slot(J), 1]], [change(K, 1, 1)])
    if (bad === 'group') deltaOn(s, w0, [[slot(X), 1]], [change(X, 1, 1)])
    if (bad === 'number') deltaOn(s, { ...w0, sub: { ...w0.sub, sub: 99 } }, [[slot(K), 1]], [change(K, 1, 1)])
    await go(s)
    assert.ok(s.closed.includes(w0.link), bad)
    assert.equal(s.faults.length, 1, bad)
  }
})

// ---- An expiry (spec/SURFACE.md 5.13) ----


// C4 of spec/SURFACE.md 5.13 (pick 11): an expiry, record kind 3, folds as any whole remove.
// Planted: kind 3 folded as nothing (select.ts) turns it red.

/** An expiry of `key` at `seq`: the slot leader's own stream, its number and floor the slot's sequence (stream-numbers.12). */
const expiryOf = (key: string, seq: number): LogRecord => ({
  seq, more: NONE, tail: NONE, reason: 'ttl',
  body: { kind: 'change', numbers: { stream: 0n, number: seq, floor: seq }, change: { type: 'remove', rows: [key], path: [], at: null, value: undefined } },
})


test('C4: an expiry record (kind 3, reason ttl) in a DELTA removes its row from a whole resource\'s selection, its diff a remove (writer-time.5)', async () => {
  const { s, f } = await start()
  const k = keeper()
  const h = f.data.connect(k.fn)
  await h.ready
  const w0 = whole(s, 0)
  deltaOn(s, w0, [[slot(K), 1], [slot(J), 1]], [change(K, 1, { n: 1 }), change(J, 1, 2)], EPOCH_MS)
  await go(s)
  assert.deepEqual([h.value[K], h.value[J]], [{ n: 1 }, 2])
  deltaOn(s, w0, [[slot(K), 2]], [expiryOf(K, 2)], EPOCH_MS + 1)
  await go(s)
  assert.equal(h.value[K], undefined, 'gone')
  assert.equal(h.value[J], 2, 'another row stays')
  const last = k.got.at(-1)!.c
  assert.deepEqual(last.diff.map((e: Any) => [e.type, e.key]), [['remove', K]])
  assert.equal(seqIn(cursorOf(h.cursor).slots, slot(K)), 2, 'the cursor moved past it')
  assert.deepEqual([s.ends.length, s.faults.length], [0, 0])
})


test('C4: an expiry record in a partition\'s DELTA removes its row (writer-time.5)', async () => {
  const { s, f } = await start()
  const p = f.data[K].connect()
  await p.ready
  const ps = subOf(s, PARTITION, K)
  deltaOn(s, ps, [[slot(K), 1]], [change(K, 1, { n: 1 })], EPOCH_MS)
  await go(s)
  assert.deepEqual(p.value, { n: 1 })
  deltaOn(s, ps, [[slot(K), 2]], [expiryOf(K, 2)], EPOCH_MS + 1)
  await go(s)
  assert.equal(p.value, undefined, 'gone')
  assert.deepEqual([s.ends.length, s.faults.length], [0, 0])
})

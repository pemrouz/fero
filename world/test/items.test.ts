// world/items.ts, the world's strict reader of a take's items (SHAPES 10.3), for its monitors: each
// kind the world gives reads whole; an item cut short, a kind the world does not give,
// bytes after a body's end and a notice's flags that 10.6 does not draw are refused by name. Kind 2
// and kind 9's number in a run, call 1's entries with a run's hand-in, kind 12, a listened
// kind 7 item's bytes and kind 8.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Writer } from '../../client/src/codec/num.ts'
import { putPosition } from '../../client/src/codec/version.ts'
import { RETRY } from '../../client/src/codec/code.ts'
import { putAnswer } from '../../client/src/codec/answer.ts'
import { beginAsk, encodeAskCall, encodeAskItem, putAskBody } from '../../client/src/codec/ask.ts'
import { endMessage } from '../../client/src/codec/frame.ts'
import { putValue } from '../../client/src/codec/value.ts'
import { AGAIN, ANSWERS, BATCH, CALL, ENDED, FRESH, LEADERSHIP, MORE, NOTICES, OPENED, readHandIn, readItems, waitedBehind } from '../items.ts'
import { putChange, putHandIn } from '../../server/handler/hand.ts'

const ID = Uint8Array.from({ length: 16 }, (_, k) => k + 1)

/** A take of items, each its kind and body. */
const take = (...items: [number, Uint8Array][]): Uint8Array => {
  const w = new Writer(64)
  for (const [kind, body] of items) {
    w.u8(kind)
    w.u32(body.length)
    w.raw(body)
  }
  return w.copy()
}

const body = (fill: (w: Writer) => void): Uint8Array => {
  const w = new Writer(64)
  fill(w)
  return w.copy()
}

const leadership = body((w) => { w.raw(ID); w.u16(1); w.u8(1); w.varint(7) })
const notices = body((w) => { w.raw(ID); w.u16(0); w.u8(0); w.varint(3); putPosition(w, 0, 5); w.u8(2 | 8); w.varint(4); putPosition(w, 1, 6) })
const opened = body((w) => {
  w.varint(2); w.raw(ID); w.varint(2)
  w.u16(0); w.varint(2048); w.u16(0); w.u32(0)
  w.u16(2048); w.varint(2048); w.u16(1); w.u32(0)
  w.varint(0)
})

test('kinds 3, 7 and 10 read whole, each item named', () => {
  const t = take([LEADERSHIP, leadership], [NOTICES, notices], [OPENED, opened])
  const items = readItems(t, t.length)
  assert.deepEqual(items.map((i) => i.kind), [LEADERSHIP, NOTICES, OPENED])
  assert.deepEqual(items[0]?.group, { id: '0102030405060708090a0b0c0d0e0f10', group: 1 })
  assert.equal(items[2]?.number, 2)
  assert.deepEqual([items[1]?.listened, items[1]?.size], [false, notices.length])
})

/**
 * A listened kind 7 item, one notice a row (spec/SURFACE.md 5.15): row 3 set from no row
 * (bit 2, field 4, field 5 the byte 0), row 4 left as it was (bits 2 and 3: field 5 alone), row
 * 5 removed whole (bits 2 and 5: field 5, a value).
 */
const listened = body((w) => {
  w.raw(ID); w.u16(0)
  w.u8(4); w.varint(3); putPosition(w, 0, 6); putValue(w, { a: 'x' }); w.u8(0)
  w.u8(4 | 8); w.varint(4); putPosition(w, 0, 7); putValue(w, 'b')
  w.u8(2 | 4 | 32); w.varint(5); putPosition(w, 0, 8); putValue(w, null)
})
/** A kind 8 item: row 2 as last told, row 9 told no row. */
const again = body((w) => { w.raw(ID); w.u16(1); w.varint(2); w.u8(1); putPosition(w, 0, 4); putValue(w, 3); w.varint(9); w.u8(0) })

test('a listened kind 7 item and a kind 8 item read whole', () => {
  const t = take([NOTICES, listened], [AGAIN, again])
  const items = readItems(t, t.length)
  assert.deepEqual(items.map((i) => [i.kind, i.group?.group, i.listened, i.size]), [[NOTICES, 0, true, listened.length], [AGAIN, 1, undefined, again.length]])
  const refused = (k: number, b: Uint8Array, why: RegExp): void => {
    const x = take([k, b])
    assert.throws(() => readItems(x, x.length), (e: Error) => why.test(e.message))
  }
  const notice = (...each: ((w: Writer) => void)[]): Uint8Array => body((w) => { w.raw(ID); w.u16(0); for (const f of each) f(w) })
  // A row's second notice, with bit 2 or without, and a notice with it clear, in a listened item.
  refused(NOTICES, notice((w) => { w.u8(4); w.varint(3); putPosition(w, 0, 5); putValue(w, 1); w.u8(0) }, (w) => { w.u8(4); w.varint(3); putPosition(w, 0, 6); putValue(w, 2); w.u8(0) }), /row 3 has two notices in one item/)
  refused(NOTICES, notice((w) => { w.u8(4); w.varint(3); putPosition(w, 0, 5); putValue(w, 1); w.u8(0) }, (w) => { w.u8(0); w.varint(3); putPosition(w, 0, 6); putValue(w, 2) }), /row 3 has two notices in one item/)
  refused(NOTICES, notice((w) => { w.u8(4); w.varint(3); putPosition(w, 0, 5); putValue(w, 1); w.u8(0) }, (w) => { w.u8(0); w.varint(4); putPosition(w, 0, 6); putValue(w, 2) }), /row 4's notice with flags 0 in a listened item/)
  // A row twice in a lean item; bit 2 after a lean first notice; bit 4, not built; bits 3 and 5 both.
  refused(NOTICES, notice((w) => { w.u8(0); w.varint(3); putPosition(w, 0, 5) }, (w) => { w.u8(2 | 32); w.varint(3); putPosition(w, 0, 6) }), /row 3 has two notices in one item/)
  refused(NOTICES, notice((w) => { w.u8(0); w.varint(3); putPosition(w, 0, 5) }, (w) => { w.u8(4); w.varint(4); putPosition(w, 0, 6); w.u8(0) }), /row 4's notice with flags 4 in a lean item/)
  refused(NOTICES, notice((w) => { w.u8(4 | 16); w.varint(3); putPosition(w, 0, 5); putValue(w, 1); w.u8(0) }), /a notice's flags 20/)
  refused(NOTICES, notice((w) => { w.u8(2 | 8 | 32); w.varint(3); putPosition(w, 0, 5) }), /a notice's flags 42/)
  // A listened notice's bytes cut short, and its bytes before missing.
  refused(NOTICES, notice((w) => { w.u8(4); w.varint(3); putPosition(w, 0, 5) }), /its body does not read/)
  refused(NOTICES, notice((w) => { w.u8(4 | 8); w.varint(3); putPosition(w, 0, 5) }), /row 3's bytes before cut short/)
  // Kind 8: no row, a row twice or falling, a flag of 2, a row cut short.
  refused(AGAIN, body((w) => { w.raw(ID); w.u16(0) }), /kind 8: no row/)
  refused(AGAIN, body((w) => { w.raw(ID); w.u16(0); w.varint(4); w.u8(0); w.varint(4); w.u8(0) }), /row 4 after row 4/)
  refused(AGAIN, body((w) => { w.raw(ID); w.u16(0); w.varint(4); w.u8(0); w.varint(2); w.u8(0) }), /row 2 after row 4/)
  refused(AGAIN, body((w) => { w.raw(ID); w.u16(0); w.varint(4); w.u8(2) }), /a flag of 2/)
  refused(AGAIN, body((w) => { w.raw(ID); w.u16(0); w.varint(4); w.u8(1); putPosition(w, 0, 5) }), /its body does not read/)
})

/** A kind 9 item's body: link `link`, ask number `ask`, number `run` in a run, then an ANSWER to ask `said`, done with a version, or `retry` after `after` ms. */
const answered = (link: number, ask: number, said = ask, run = 0, after: number | null = null): Uint8Array => body((w) => {
  w.u32(link); w.varint(ask); w.varint(run)
  const code = after === null ? 0 : RETRY
  putAnswer(w, { ask: said, stage: 0, code, version: after === null ? { epoch: 0, seq: 3 } : null, skipped: false, retryAfter: after, where: null, current: null, reason: null, result: null, methods: 0, check: null, home: null })
})

test('kind 9 reads whole, named by its ask number and its number in a run', () => {
  const t = take([NOTICES, notices], [ANSWERS, answered(0, 7)], [ANSWERS, answered(0, 300)], [ANSWERS, answered(9, 4, 4, 2)])
  const items = readItems(t, t.length)
  assert.deepEqual(items.map((i) => [i.kind, i.number, i.link, i.run]), [[NOTICES, undefined, undefined, undefined], [ANSWERS, 7, 0, 0], [ANSWERS, 300, 0, 0], [ANSWERS, 4, 9, 2]])
  // Its code is kept, for the turn monitor's retry check.
  assert.deepEqual(items.map((i) => i.code), [undefined, 0, 0, 0])
  // So is its retry-after: the early `retry` after 100 ms is not the monitor's case (server/DESIGN.md 2.9).
  const r = take([ANSWERS, answered(0, 8, 8, 0, 100)], [ANSWERS, answered(0, 9)])
  assert.deepEqual(readItems(r, r.length).map((i) => [i.code, i.after]), [[RETRY, 100], [0, null]])
})

test('the turn monitor names a judge-shaped retry of an own ask, and not the early open', () => {
  // The judge's `retry` carries field 6 as 0 (server/DESIGN.md 2.9); the early open's, 100 ms (HEAL 2.13).
  const t = take([ANSWERS, answered(0, 8, 8, 0, 0)], [ANSWERS, answered(0, 9, 9, 0, 100)], [ANSWERS, answered(0, 10)], [ANSWERS, answered(4, 11, 11, 3, 0)])
  assert.deepEqual(readItems(t, t.length).map(waitedBehind), [true, false, false, false])
})

test('kind 12 reads whole: a point from 1, then 0 reached or 1 not, and no byte after', () => {
  const t = take([FRESH, Uint8Array.of(0xac, 0x02, 0)], [FRESH, Uint8Array.of(1, 1)])
  assert.deepEqual(readItems(t, t.length).map((i) => [i.kind, i.number, i.reached]), [[FRESH, 300, true], [FRESH, 1, false]])
  for (const [b, why] of [[[0, 0], /point 0/], [[3, 2], /a state of 2/], [[3, 0, 0], /bytes after the state/], [[3], /./]] as const) {
    const x = take([FRESH, Uint8Array.from(b)])
    assert.throws(() => readItems(x, x.length), (e: Error) => why.test(e.message))
  }
})

test('kind 13 reads only last, with no body, after another item', () => {
  const t = take([FRESH, Uint8Array.of(1, 0)], [MORE, new Uint8Array(0)])
  assert.deepEqual(readItems(t, t.length).map((i) => i.kind), [FRESH, MORE])
  for (const [x, why] of [
    [take([MORE, new Uint8Array(0)]), /alone in its take/],
    [take([FRESH, Uint8Array.of(1, 0)], [MORE, Uint8Array.of(0)]), /a body of 1 bytes/],
    [take([MORE, new Uint8Array(0)], [FRESH, Uint8Array.of(1, 0)]), /an item after it/],
  ] as const) {
    assert.throws(() => readItems(x, x.length), (e: Error) => why.test(e.message))
  }
})

/** A kind 2 item's body: `link`, then a whole ASK of a call of `method` on `rows`, ask `ask`. */
const called = (link: number, ask: number, method: string, rows: string[]): Uint8Array => body((w) => {
  w.u32(link)
  const call = encodeAskCall({ method, arg: 1 })
  const at = beginAsk(w, {
    ask, kind: 'call', resource: ID, check: null, numbers: rows.length === 0 ? { stream: 0n, number: 0, floor: 0, before: 0 } : { stream: 5n, number: 1, floor: 0, before: 0 },
    copy: 0, callId: 1, timeLeft: 100, stage: 0, rows, path: [],
  }, call)
  putAskBody(w, call)
  endMessage(w, at)
})

test('kind 2 reads whole: the link, then a path call\'s or a root call\'s whole ASK', () => {
  const t = take([OPENED, opened], [CALL, called(9, 3, 'stamp', ['p1'])], [CALL, called(9, 4, 'fan', [])], [CALL, called(0x8000_0000, 1, 'relay', ['p1'])])
  assert.deepEqual(readItems(t, t.length).map((i) => [i.kind, i.link, i.number, i.method]), [
    [OPENED, undefined, 2, undefined], [CALL, 9, 3, 'stamp'], [CALL, 9, 4, 'fan'], [CALL, 0x8000_0000, 1, 'relay'],
  ])
  const refused = (b: Uint8Array, why: RegExp): void => {
    const x = take([CALL, b])
    assert.throws(() => readItems(x, x.length), (e: Error) => why.test(e.message))
  }
  refused(Uint8Array.from([...called(9, 3, 'stamp', ['p1']), 0]), /left in the item/)
  const verb = called(9, 3, 'stamp', ['p1'])
  verb[4] = 0x21
  refused(verb, /verb 33, not an ASK/)
})

test('call 1\'s entries: own asks and runs\' hand-ins, each read strictly', () => {
  const hand = (numbers: number[], tail: number[] = []): Uint8Array => {
    const w = new Writer(64)
    putHandIn(w, { resource: ID, group: 1, link: 9, ask: 3 }, { kind: 'ended', value: body((v) => putValue(v, 'ok')) }, numbers.length)
    for (const n of numbers) putChange(w, n, encodeAskItem({ kind: 'write', write: { change: { type: 'update', rows: ['p1'], path: [], at: null, value: n }, guard: { kind: 'none' } } }).bytes)
    w.raw(Uint8Array.from(tail))
    return w.copy()
  }
  const entry = (verb: number, flags: number, b: Uint8Array): Uint8Array => body((w) => { w.u32(0); w.u8(verb); w.u8(flags); w.u32(b.length); w.raw(b) })
  assert.deepEqual(readHandIn(entry(0, 0, hand([1, 4]))), { own: 0, hands: [{ link: 9, ask: 3, numbers: [1, 4] }], notes: 0 })
  assert.throws(() => readHandIn(entry(0, 0, hand([2, 2]))), /numbered 2/)
  assert.throws(() => readHandIn(entry(0, 0, hand([1], [0]))), /bytes after/)
  assert.throws(() => readHandIn(entry(0, 1, hand([1]))), /verb 0, flags 1/)
})

test('an empty take reads as no item, and only the first n bytes are read', () => {
  assert.deepEqual(readItems(new Uint8Array(8), 0), [])
  const t = take([LEADERSHIP, leadership])
  const room = new Uint8Array(t.length + 9)
  room.set(t)
  room[t.length] = 99
  assert.equal(readItems(room, t.length).length, 1)
})

test('what does not read is refused by name', () => {
  const refused = (t: Uint8Array, why: RegExp): void => {
    assert.throws(() => readItems(t, t.length), (e: Error) => e.message.startsWith('a take\'s item at byte') && why.test(e.message))
  }
  // A head cut short, and a body past the take's end.
  refused(Uint8Array.of(LEADERSHIP, 1, 0), /a head cut short/)
  refused(take([LEADERSHIP, leadership]).subarray(0, 12), /past the take's end/)
  // A kind the world does not give.
  refused(take([4, leadership]), /kind 4: a kind the world does not give/)
  // Bytes after a body's end.
  refused(take([LEADERSHIP, Uint8Array.from([...leadership, 0])]), /bytes after the term/)
  refused(take([OPENED, Uint8Array.from([...opened, 0])]), /bytes after the row count/)
  // Leadership gained 2; a notice of change type 3; a notice that says something listened (bit
  // 2) with no bytes after its version.
  refused(take([LEADERSHIP, body((w) => { w.raw(ID); w.u16(1); w.u8(2); w.varint(7) })]), /a gained flag of 2/)
  refused(take([NOTICES, body((w) => { w.raw(ID); w.u16(0); w.u8(3); w.varint(3); putPosition(w, 0, 5) })]), /a notice's flags 3/)
  refused(take([NOTICES, body((w) => { w.raw(ID); w.u16(0); w.u8(4); w.varint(3); putPosition(w, 0, 5) })]), /its body does not read/)
  refused(take([NOTICES, body((w) => { w.raw(ID); w.u16(0) })]), /no notice/)
  // A layout with a hole, and resource number 0.
  refused(take([OPENED, body((w) => { w.varint(2); w.raw(ID); w.varint(1); w.u16(0); w.varint(2048); w.u16(0); w.u32(0); w.varint(0) })]), /ends at slot 2048/)
  refused(take([OPENED, Uint8Array.from([0, ...opened.subarray(1)])]), /resource number 0/)
  // A batch and an end that do not read.
  refused(take([BATCH, body((w) => { w.varint(1); w.raw(ID); w.u16(0); w.u8(0) })]), /its body does not read/)
  refused(take([ENDED, body((w) => { w.varint(1); w.u8(0) })]), /its body does not read/)
  // An item's sub number and its END body's must name one subscription.
  refused(take([ENDED, body((w) => { w.varint(4); w.varint(5); w.u8(RETRY) })]), /sub 4 with an END body for sub 5/)
  // Kind 9: an own ask's on another local link, another ask number, bytes after the message, another verb, a body that does not read.
  refused(take([ANSWERS, answered(1, 7)]), /local link 1/)
  refused(take([ANSWERS, answered(0, 7, 8)]), /ask 7 with an ANSWER to ask 8/)
  refused(take([ANSWERS, Uint8Array.from([...answered(0, 7), 0])]), /left in the item/)
  const verb = answered(0, 7)
  verb[6] = 0x20
  refused(take([ANSWERS, verb]), /verb 32, not an ANSWER/)
  refused(take([ANSWERS, leadership]), /local link|not an ANSWER|does not read/)
})

// world/items.ts, the world's strict reader of a take's items (SHAPES 10.3), for its monitors: each
// kind slice 1a's world gives reads whole; an item cut short, a kind the world does not give,
// bytes after a body's end and a notice's flags that name a listener are refused by name. Since
// S7a, kind 2 and kind 9's number in a run, and call 1's entries with a run's hand-in; since S5c,
// kind 12.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Writer } from '../../client/src/codec/num.ts'
import { putPosition } from '../../client/src/codec/version.ts'
import { RETRY } from '../../client/src/codec/flow.ts'
import { putAnswer } from '../../client/src/codec/answer.ts'
import { beginAsk, encodeAskCall, encodeAskItem, putAskBody } from '../../client/src/codec/ask.ts'
import { endMessage } from '../../client/src/codec/frame.ts'
import { putValue } from '../../client/src/codec/value.ts'
import { ANSWERS, BATCH, CALL, ENDED, FRESH, LEADERSHIP, NOTICES, OPENED, readEntries, readItems } from '../items.ts'
import { putChange, putHandIn } from '../../server/hand.ts'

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
})

/** A kind 9 item's body: link `link`, ask number `ask`, number `run` in a run, then an ANSWER to ask `said`, done with a version. */
const answered = (link: number, ask: number, said = ask, run = 0): Uint8Array => body((w) => {
  w.u32(link); w.varint(ask); w.varint(run)
  putAnswer(w, { ask: said, stage: 0, code: 0, version: { epoch: 0, seq: 3 }, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, methods: 0, check: null })
})

test('kind 9 reads whole, named by its ask number (S5a) and its number in a run (S7a)', () => {
  const t = take([NOTICES, notices], [ANSWERS, answered(0, 7)], [ANSWERS, answered(0, 300)], [ANSWERS, answered(9, 4, 4, 2)])
  const items = readItems(t, t.length)
  assert.deepEqual(items.map((i) => [i.kind, i.number, i.link, i.run]), [[NOTICES, undefined, undefined, undefined], [ANSWERS, 7, 0, 0], [ANSWERS, 300, 0, 0], [ANSWERS, 4, 9, 2]])
  // Its code is kept, for the turn monitor's retry check (S7b).
  assert.deepEqual(items.map((i) => i.code), [undefined, 0, 0, 0])
})

test('kind 12 reads whole: a point from 1, then 0 reached or 1 not, and no byte after (S5c)', () => {
  const t = take([FRESH, Uint8Array.of(0xac, 0x02, 0)], [FRESH, Uint8Array.of(1, 1)])
  assert.deepEqual(readItems(t, t.length).map((i) => [i.kind, i.number, i.reached]), [[FRESH, 300, true], [FRESH, 1, false]])
  for (const [b, why] of [[[0, 0], /point 0/], [[3, 2], /a state of 2/], [[3, 0, 0], /bytes after the state/], [[3], /./]] as const) {
    const x = take([FRESH, Uint8Array.from(b)])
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

test('kind 2 reads whole: the link, then a path call\'s or (S7b) a root call\'s whole ASK (S7a)', () => {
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

test('call 1\'s entries: own asks and runs\' hand-ins, each read strictly (S7a)', () => {
  const hand = (numbers: number[], tail: number[] = []): Uint8Array => {
    const w = new Writer(64)
    putHandIn(w, { resource: ID, group: 1, link: 9, ask: 3 }, { kind: 'ended', value: body((v) => putValue(v, 'ok')) }, numbers.length)
    for (const n of numbers) putChange(w, n, encodeAskItem({ kind: 'write', write: { change: { type: 'update', rows: ['p1'], path: [], at: null, value: n }, guard: { kind: 'none' } } }).bytes)
    w.raw(Uint8Array.from(tail))
    return w.copy()
  }
  const entry = (verb: number, flags: number, b: Uint8Array): Uint8Array => body((w) => { w.u32(0); w.u8(verb); w.u8(flags); w.u32(b.length); w.raw(b) })
  assert.deepEqual(readEntries(entry(0, 0, hand([1, 4]))), { own: 0, hands: [{ link: 9, ask: 3, numbers: [1, 4] }] })
  assert.throws(() => readEntries(entry(0, 0, hand([2, 2]))), /numbered 2/)
  assert.throws(() => readEntries(entry(0, 0, hand([1], [0]))), /bytes after/)
  assert.throws(() => readEntries(entry(0, 1, hand([1]))), /verb 0, flags 1/)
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
  refused(take([8, leadership]), /kind 8: a kind slice 1a's world does not give/)
  // Bytes after a body's end.
  refused(take([LEADERSHIP, Uint8Array.from([...leadership, 0])]), /bytes after the term/)
  refused(take([OPENED, Uint8Array.from([...opened, 0])]), /bytes after the row count/)
  // Leadership gained 2; a notice of change type 3; a notice that says something listens (bit 2).
  refused(take([LEADERSHIP, body((w) => { w.raw(ID); w.u16(1); w.u8(2); w.varint(7) })]), /a gained flag of 2/)
  refused(take([NOTICES, body((w) => { w.raw(ID); w.u16(0); w.u8(3); w.varint(3); putPosition(w, 0, 5) })]), /a notice's flags 3/)
  refused(take([NOTICES, body((w) => { w.raw(ID); w.u16(0); w.u8(4); w.varint(3); putPosition(w, 0, 5) })]), /a notice's flags 4/)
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

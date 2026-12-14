// world/items.ts, the world's strict reader of a take's items (SHAPES 10.3), for its monitors: each
// kind slice 1a's world gives reads whole; an item cut short, a kind the world does not give,
// bytes after a body's end and a notice's flags that name a listener are refused by name.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Writer } from '../../client/src/codec/num.ts'
import { putPosition } from '../../client/src/codec/version.ts'
import { RETRY } from '../../client/src/codec/flow.ts'
import { putAnswer } from '../../client/src/codec/answer.ts'
import { ANSWERS, BATCH, ENDED, LEADERSHIP, NOTICES, OPENED, readItems } from '../items.ts'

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

/** A kind 9 item's body: local link `link`, ask number `ask`, then an ANSWER to ask `said`, done with a version. */
const answered = (link: number, ask: number, said = ask): Uint8Array => body((w) => {
  w.u32(link); w.varint(ask)
  putAnswer(w, { ask: said, stage: 0, code: 0, version: { epoch: 0, seq: 3 }, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, methods: 0, check: null })
})

test('kind 9 reads whole, named by its ask number (S5a)', () => {
  const t = take([NOTICES, notices], [ANSWERS, answered(0, 7)], [ANSWERS, answered(0, 300)])
  const items = readItems(t, t.length)
  assert.deepEqual(items.map((i) => [i.kind, i.number]), [[NOTICES, undefined], [ANSWERS, 7], [ANSWERS, 300]])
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
  refused(take([2, leadership]), /kind 2: a kind slice 1a's world does not give/)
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
  // Kind 9: another local link, another ask number, bytes after the message, another verb, a body that does not read.
  refused(take([ANSWERS, answered(1, 7)]), /local link 1/)
  refused(take([ANSWERS, answered(0, 7, 8)]), /ask 7 with an ANSWER to ask 8/)
  refused(take([ANSWERS, Uint8Array.from([...answered(0, 7), 0])]), /left in the item/)
  const verb = answered(0, 7)
  verb[5] = 0x20
  refused(take([ANSWERS, verb]), /verb 32, not an ANSWER/)
  refused(take([ANSWERS, leadership]), /local link|not an ANSWER|does not read/)
})

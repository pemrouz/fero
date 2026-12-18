// `decodeHealth` (spec/SHELL.md 2.12, "H9's review fixes", pick 3): call 4's bytes read into a
// `Health`, on hand-made bytes, each field a different number so that two read in the wrong
// order cannot agree. The live read, over the addon, is live.test.ts's.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { decodeHealth } from '../shell.ts'

const id = (fill: number): Uint8Array => new Uint8Array(16).fill(fill)
/** A row: its kind, its body's length as a varint under 128, and its body. */
const row = (kind: number, ...body: number[]): number[] => [kind, body.length, ...body]
const bytes = (...rows: number[][]): Uint8Array => Uint8Array.from(rows.flat())

test('call 4 is read by each row\'s kind: the durable mark, each group\'s numbers in order, each link, and a kind it does not know is passed over', () => {
  const orders = id(0xab), other = id(0x0c)
  const got = decodeHealth(bytes(
    row(3, 9),
    row(1, ...orders, 1, 0, 1, 7, 3, 11, 13),
    row(9, 1, 2),
    row(1, ...other, 0x02, 0x01, 2, 0xc8, 0x01, 2, 0xac, 0x02, 5),
    row(2, 5, 0, 0, 0),
    row(1, ...id(0xee), 0, 0, 0, 0, 0, 0, 0),
    row(2, 0x10, 0x27, 0, 0),
  ), (r) => (r.every((b) => b === 0xab) ? 'orders' : undefined))
  assert.equal(got.durable, 9)
  assert.deepEqual(got.groups, [
    { name: 'orders', id: 'ab'.repeat(16), group: 1, role: 'leads', term: 7, leader: 3, commit: 11, applied: 13 },
    { name: null, id: '0c'.repeat(16), group: 0x0102, role: 'follows', term: 200, leader: 2, commit: 300, applied: 5 },
    { name: null, id: 'ee'.repeat(16), group: 0, role: 'none', term: 0, leader: 0, commit: 0, applied: 0 },
  ])
  assert.deepEqual(got.links, [5, 10_000])
})

test('call 4 with nothing in it is no durable mark, no group and no link', () => {
  assert.deepEqual(decodeHealth(new Uint8Array(0), () => 'x'), { durable: null, groups: [], links: [] })
})

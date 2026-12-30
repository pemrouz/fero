// `decodeHealth` (spec/SHELL.md 2.12): call 4's bytes read into a `Health`, on hand-made
// bytes, each field a different number so that two read in the wrong order cannot agree. The
// live read, over the addon, is live.test.ts's.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { decodeHealth, storeFile, waiting } from '../shell.ts'
import { holderLine } from '../main.ts'
import { fero } from '../open.ts'
import { OPENED, WAITS } from '../items.ts'
import { aroundMain, opened, take, waits } from './stub.ts'

const id = (fill: number): Uint8Array => new Uint8Array(16).fill(fill)
/** A row: its kind, its body's length as a varint under 128, and its body. */
const row = (kind: number, ...body: number[]): number[] => [kind, body.length, ...body]
const bytes = (...rows: number[][]): Uint8Array => Uint8Array.from(rows.flat())

test('call 4 is read by each row\'s kind: the durable mark, each group\'s numbers in order, each link, and a kind it does not know is passed over', () => {
  const orders = id(0xab), other = id(0x0c)
  const got = decodeHealth(bytes(
    row(3, 9),
    row(1, ...orders, 1, 0, 1, 7, 3, 11, 13, 17, 19),
    row(9, 1, 2),
    row(1, ...other, 0x02, 0x01, 2, 0xc8, 0x01, 2, 0xac, 0x02, 5, 4, 6),
    row(2, 5, 0, 0, 0),
    row(1, ...id(0xee), 0, 0, 0, 0, 0, 0, 0, 0, 0),
    row(2, 0x10, 0x27, 0, 0),
  ), (r) => (r.every((b) => b === 0xab) ? 'orders' : undefined))
  assert.equal(got.durable, 9)
  assert.deepEqual(got.groups, [
    { name: 'orders', id: 'ab'.repeat(16), group: 1, role: 'leads', term: 7, leader: 3, commit: 11, applied: 13, voters: 17, learners: 19 },
    { name: null, id: '0c'.repeat(16), group: 0x0102, role: 'follows', term: 200, leader: 2, commit: 300, applied: 5, voters: 4, learners: 6 },
    { name: null, id: 'ee'.repeat(16), group: 0, role: 'none', term: 0, leader: 0, commit: 0, applied: 0, voters: 0, learners: 0 },
  ])
  assert.deepEqual(got.links, [5, 10_000])
})

test('call 4 with nothing in it is no durable mark, no group and no link', () => {
  assert.deepEqual(decodeHealth(new Uint8Array(0), () => 'x'), { durable: null, groups: [], links: [], waits: [] })
})

test('the store\'s file for a name is `objects` beside the dir, named by SHAPES 6.1\'s name hash', () => {
  // The kernel's row of the page's value: `shop`, `orders`.
  assert.equal(storeFile({ project: 'shop', dir: '/r/m1' }, 'orders'), '/r/objects/id-8ef0e4e12b4121a641f2e4e12b4221a6')
})

test('an open that waits for a holder (kind 15) is said once in the log and listed until its home group names a leader', async () => {
  const said: string[] = []
  const file = (n: string): string => `/r/objects/id-${n}`
  await aroundMain({ say: (l) => { said.push(l) }, store: file }, async (line, m) => {
    void fero('orders', { server: true })
    void fero('totals', { server: true })
    const since = 1_700_000_000_005
    line.takes.push(take([WAITS, waits(1, since)], [WAITS, waits(1, since)], [OPENED, opened(1)]))
    m.turn()
    assert.deepEqual(said, [holderLine('orders', file('orders'))])
    assert.match(said[0] ?? '', /^orders is waiting for its data\. .* no server has answered for it yet\. .* Only if no copy of its data is left anywhere: stop every server, delete \/r\/objects\/id-orders, and start again: orders is then made new and empty\.$/)
    const w = { name: 'orders', state: 'waits for a holder', since, file: file('orders') }
    assert.deepEqual(m.holders(), [w])
    const row = (leader: number, group = 0) => ({ name: 'orders', id: '01', group, role: 'follows' as const, term: 1, leader, commit: 0, applied: 0, voters: 1, learners: 0 })
    assert.deepEqual(waiting(m.holders(), [row(0), row(2, 1)]), [w], 'no leader of group 0: it waits')
    assert.deepEqual(waiting(m.holders(), [row(2)]), [], 'group 0 names a leader: it waits no longer')
    // An item of a number this life never opened says nothing.
    line.takes.push(take([WAITS, waits(7, since)]))
    m.turn()
    assert.equal(said.length, 1)
  })
})

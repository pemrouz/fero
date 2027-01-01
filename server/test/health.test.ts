// `decodeHealth` (spec/SHELL.md 2.12): call 4's bytes read into a `Health`, on hand-made
// bytes, each field a different number so that two read in the wrong order cannot agree. The
// live read, over the addon, is live.test.ts's.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type GroupHealth, decodeHealth, health, isUp, storeFile, waiting } from '../shell.ts'
import { waitLine } from '../main.ts'
import type { Why } from '../line.ts'
import { FeroError } from '../../client/src/error.ts'
import { fero } from '../open.ts'
import { world } from '../test-world/world.ts'
import { LEADERSHIP, OPENED, WAITS } from '../items.ts'
import './solo.ts'
import { aroundMain, leadership, opened, outcome, take, waits } from './stub.ts'

const id = (fill: number): Uint8Array => new Uint8Array(16).fill(fill)
/** A row: its kind, its body's length as a varint under 128, and its body. */
const row = (kind: number, ...body: number[]): number[] => [kind, body.length, ...body]
const bytes = (...rows: number[][]): Uint8Array => Uint8Array.from(rows.flat())

test('call 4 is read by each row\'s kind: the durable mark, each group\'s numbers in order, each link, each other server of the folder, and a kind it does not know is passed over', () => {
  const orders = id(0xab), other = id(0x0c)
  const got = decodeHealth(bytes(
    row(3, 9),
    row(1, ...orders, 1, 0, 1, 7, 3, 11, 13, 17, 19, 0),
    row(9, 1, 2),
    row(1, ...other, 0x02, 0x01, 2, 0xc8, 0x01, 2, 0xac, 0x02, 5, 4, 6, 0),
    row(2, 5, 0, 0, 0),
    row(1, ...id(0xee), 0, 0, 0, 0, 0, 0, 0, 0, 0, 0),
    row(1, ...id(0xcc), 0, 0, 3, 0, 0, 6, 6, 0, 0, 3, 0x61, 0x3a, 0x31),
    row(2, 0x10, 0x27, 0, 0),
    row(6, 3, 0x61, 0x3a, 0x31),
    row(6, 1, 0x62),
  ), (r) => (r.every((b) => b === 0xab) ? 'orders' : undefined))
  assert.equal(got.durable, 9)
  assert.deepEqual(got.groups, [
    { name: 'orders', id: 'ab'.repeat(16), group: 1, role: 'leads', term: 7, leader: 3, commit: 11, applied: 13, voters: 17, learners: 19, holder: null },
    { name: null, id: '0c'.repeat(16), group: 0x0102, role: 'follows', term: 200, leader: 2, commit: 300, applied: 5, voters: 4, learners: 6, holder: null },
    { name: null, id: 'ee'.repeat(16), group: 0, role: 'none', term: 0, leader: 0, commit: 0, applied: 0, voters: 0, learners: 0, holder: null },
    { name: null, id: 'cc'.repeat(16), group: 0, role: 'reads', term: 0, leader: 0, commit: 6, applied: 6, voters: 0, learners: 0, holder: 'a:1' },
  ])
  const up = (...at: number[]): boolean => isUp({ ...got, groups: at.map((i) => got.groups[i]!) })
  assert.deepEqual([up(0, 1, 3), up(3), up(0, 2), up()], [true, true, false, false], 'up once each group has a leader it knows or reads along with')
  assert.deepEqual([got.links, got.beside], [[5, 10_000], ['a:1', 'b']])
})

test('call 4 with nothing in it is no durable mark, no group and no link', () => {
  assert.deepEqual(decodeHealth(new Uint8Array(0), () => 'x'), { durable: null, groups: [], links: [], beside: [], waits: [] })
})

test('the store\'s file for a name is `objects` beside the dir, named by SHAPES 6.1\'s name hash', () => {
  // The kernel's row of the page's value: `shop`, `orders`.
  assert.equal(storeFile({ project: 'shop', dir: '/r/m1' }, 'orders'), '/r/objects/id-8ef0e4e12b4121a641f2e4e12b4221a6')
})

const file = (n: string): string => `/r/objects/id-${n}`
const since = 1_700_000_000_005

/** Call 4's row of `group` of `orders`, whose leader is `leader`, as `decodeHealth` gives it. */
const copy = (leader: number, group = 0): GroupHealth => ({ name: 'orders', id: '01', group, role: 'follows', term: 1, leader, commit: 0, applied: 0, voters: 1, learners: 0, holder: null })

test('an open that waits for a holder (kind 15) is said once in the log and listed until its home group names a leader', async () => {
  const said: string[] = []
  await aroundMain({ say: (l) => { said.push(l) }, store: file }, async (line, m) => {
    void fero('orders', { server: true })
    void fero('totals', { server: true })
    line.takes.push(take([WAITS, waits(1, since)], [WAITS, waits(1, since)], [OPENED, opened(1)]))
    m.turn()
    const w = waitLine('orders', since, null, file('orders'))
    assert.deepEqual(said, [w.line])
    assert.match(w.line, /^orders is waiting for its data\. .* no server has answered for it yet\. .* Only if no copy of its data is left anywhere: stop every server, delete \/r\/objects\/id-orders, and start again: orders is then made new and empty\.$/)
    assert.deepEqual([w.state, w.since, w.file], ['waits for a holder', since, file('orders')])
    assert.deepEqual(m.holders(), [w])
    assert.deepEqual(waiting(m.holders(), [copy(0), copy(2, 1)]), [w], 'no leader of group 0: it waits')
    assert.deepEqual(waiting(m.holders(), [copy(2)]), [], 'group 0 names a leader: it waits no longer')
    // An item of a number this life never opened says nothing.
    line.takes.push(take([WAITS, waits(7, since)]))
    m.turn()
    assert.equal(said.length, 1)
  })
})

test('a table another server holds: the line names it, its computer and its record; said again once another server holds it, or once it was led here (DISK 2.10)', async () => {
  const said: string[] = []
  let why: Why | null = null
  await aroundMain({ say: (l) => { said.push(l) }, store: file, why: () => why, now: () => since + 50 }, async (line, m) => {
    const open = fero('orders', { server: true })
    const turn = (...items: [number, Uint8Array][]): void => { line.takes.push(take(...items)); m.turn() }
    // The holder was gone by the time the main thread asked: the table is about to be held.
    turn([WAITS, waits(1, since)])
    assert.deepEqual([said, m.holders()], [[], []])
    why = { state: 'held', address: '10.0.0.2:4000', machine: 'host-b', file: '/r/data/#log/ab' }
    turn([WAITS, waits(1, since)])
    turn([WAITS, waits(1, since)])
    assert.equal(said.length, 1, 'said once')
    assert.match(said[0]!, /^orders is waiting for the server at 10\.0\.0\.2:4000, .*machine id is host-b.* delete \/r\/data\/#log\/ab: orders then opens here\.$/)
    // 10.0.0.2 stopped, and 10.0.0.3 took the table before this server did.
    why = { ...why, address: '10.0.0.3:4000', file: '/r/data/#log/cc' }
    turn([WAITS, waits(1, since)])
    assert.match(said[1] ?? '', /10\.0\.0\.3:4000.*#log\/cc/)
    assert.deepEqual(m.holders(), [{ name: 'orders', state: 'waits for a holder', since, file: '/r/data/#log/cc', line: said[1] }])
    assert.equal(await outcome(open), 'waiting')
    turn([OPENED, opened(1)], [LEADERSHIP, leadership(1, true, 3)])
    assert.equal(m.holders().length, 1, 'its home group is not led yet')
    turn([LEADERSHIP, leadership(0, true, 3)])
    assert.deepEqual(m.holders(), [])
    turn([WAITS, waits(1, since + 40)])
    assert.deepEqual([said.length, m.holders()[0]?.since], [3, since + 40], 'lost after it was led: said again')
  })
})

test('a table read along with the server that holds it: nothing is said, and a line said before is health\'s no more (DISK 2.13)', async () => {
  const said: string[] = []
  let why: Why | null = { state: 'followed' }
  await aroundMain({ say: (l) => { said.push(l) }, store: file, why: () => why, now: () => since + 20_000 }, async (line, m) => {
    void fero('orders', { server: true })
    const turn = (): void => { line.takes.push(take([WAITS, waits(1, since)])); m.turn() }
    turn()
    assert.deepEqual([said, m.holders()], [[], []])
    why = { state: 'held', address: '10.0.0.3:4000', machine: 'host-b', file: '/r/data/#log/cc' }
    turn()
    assert.equal(m.holders().length, 1, 'its lines did not read here')
    why = { state: 'followed' }
    turn()
    assert.deepEqual([said.length, m.holders()], [1, []])
  })
})

test('an open no server was known to hold, once one does: the line names it, and no more what to delete to make the table new', async () => {
  const said: string[] = []
  let why: Why | null = null
  await aroundMain({ say: (l) => { said.push(l) }, store: file, why: () => why, now: () => since + 20_000 }, async (line, m) => {
    void fero('orders', { server: true })
    const turn = (): void => { line.takes.push(take([WAITS, waits(1, since)])); m.turn() }
    turn()
    assert.match(m.holders()[0]?.line ?? '', /no server has answered/)
    why = { state: 'held', address: '10.0.0.3:4000', machine: 'host-b', file: '/r/data/#log/cc' }
    turn()
    assert.match(m.holders()[0]?.line ?? '', /10\.0\.0\.3:4000.*#log\/cc/)
    assert.equal(said.length, 2)
  })
})

test('a table that finds no room on the disk: its open waits and says so, and goes on once there is room (DISK 2.3)', async () => {
  const said: string[] = []
  const why: Why = { state: 'full', code: 'disk-full', folder: '/r/data/orders', words: 'No space left on device (os error 28)' }
  await aroundMain({ say: (l) => { said.push(l) }, store: file, why: () => why }, async (line, m) => {
    const open = fero('orders', { server: true })
    const turn = (...items: [number, Uint8Array][]): void => { line.takes.push(take(...items)); m.turn() }
    turn([WAITS, waits(1, since)])
    assert.equal(said.length, 1)
    assert.match(said[0]!, /^orders is waiting for room on this server's disk: disk-full: No space left .*\/r\/data\/orders.*other tables go on/)
    assert.deepEqual(m.holders(), [{ name: 'orders', state: 'waits for room', since, file: '/r/data/orders', line: said[0] }])
    assert.equal(await outcome(open), 'waiting')
    turn([OPENED, opened(1)], [LEADERSHIP, leadership(0, true, 3)])
    assert.deepEqual(m.holders(), [])
    await open
  })
})

test('a broken table: its open fails with the refusal\'s name and words, and so does each later one; health lists it, and another table\'s open goes on (DISK 2.3)', async () => {
  const said: string[] = []
  const broken: Why = { state: 'broken', code: 'group-tainted', folder: '/r/data/orders', words: 'the row at chain 7 cannot be read' }
  let closed = 0
  const o = { say: (l: string) => { said.push(l) }, why: (n: string) => (n === 'orders' ? broken : null), closed: async () => { closed++ } }
  await aroundMain(o, async (line, m) => {
    const methods = { m: () => null }
    const opens = [fero('orders', { server: true, methods }), fero('orders', { server: true })]
    for (const p of opens) p.catch(() => {})
    const totals = fero('totals', { server: true })
    line.takes.push(take([WAITS, waits(1, since)], [WAITS, waits(1, since)], [OPENED, opened(2)]))
    m.turn()
    for (const open of [() => opens[0]!, () => opens[1]!, () => fero('orders', { server: true, methods })]) {
      const e = await outcome(open())
      assert.ok(e instanceof FeroError, String(e))
      assert.deepEqual([e.code, e.outcome, e.resource, e.message], ['group-tainted', 'refused', 'orders', `fero: group-tainted (refused): ${broken.words}`])
      assert.match(e.hint, /\/r\/data\/orders/)
    }
    assert.equal(said.length, 1)
    assert.match(said[0]!, /^orders is broken and stays closed on this server: group-tainted: the row at chain 7 cannot be read\. .*other tables go on/)
    assert.deepEqual(m.holders(), [{ name: 'orders', state: 'broken', since, file: '/r/data/orders', line: said[0] }])
    assert.equal(closed, 0, 'totals keeps the server')
    await (await totals).close()
    assert.equal(closed, 1, 'an open that failed keeps no server up')
  })
})

test('a server of 1,300 tables leaves none out of its health', async () => {
  const w = world()
  try {
    const all = await Promise.all(Array.from({ length: 1_300 }, (_, i) => fero(`t${i}`, { server: true })))
    assert.equal(health().groups.length, 2 * (all.length + 1), 'its two groups each, and those of #sessions')
  } finally { await w.close() }
})

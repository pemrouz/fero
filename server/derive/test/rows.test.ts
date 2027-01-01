// The source's rows as `fn` is given them (server/derive/DESIGN.md 2.10), alone: judge.test.ts
// runs them under a deriver's lives.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { slotOfText } from '../../../client/src/codec/slot.ts'
import { type Change, type Step } from '../../../client/src/codec/change.ts'
import { type Rec } from '../reader.ts'
import { Rows } from '../rows.ts'

const ROOM = 'general', S = slotOfText(ROOM)
const rec = (q: number, type: Change['type'], keys: readonly string[], path: readonly Step[], value?: unknown): Rec =>
  ({ s: slotOfText(keys[0] as string), q, time: 0, change: { type, rows: [...keys], path: [...path], at: null, value } })

test('rows in groups: a record\'s row is the row of its room; a life that starts before it has its row back', () => {
  const rows = new Rows(true, (e) => { throw e })
  rows.pass([rec(1, 'update', [ROOM, 'm1'], [], { text: 'hi' }), rec(2, 'update', [ROOM, 'm2'], [], { text: 'yo' })])
  assert.deepEqual([...rows.place()], [[S, 2]])
  const edit = rec(3, 'update', [ROOM, 'm1'], ['text'], 'hey'), gone = rec(4, 'remove', [ROOM, 'm2'], [])
  const want = [{ row: { text: 'hey' }, prev: { text: 'hi' } }, { row: undefined, prev: { text: 'yo' } }]
  for (let life = 0; life < 3; life++) {
    const got = [rows.run(edit), rows.run(gone)]
    assert.deepEqual(got.map((x) => ({ ...x })), want)
    for (const x of got) for (const v of [x, x.row, x.prev]) assert.ok(v === undefined || Object.isFrozen(v))
    rows.start(new Map([[S, 2n]]))
    assert.deepEqual([...rows.place()], [[S, 2]], 'back at the cursor')
  }
})

test('what a done mark has passed is let go, and not put back where the cursor read is older', () => {
  const rows = new Rows(false, (e) => { throw e })
  for (let q = 1; q <= 5; q++) rows.run(rec(q, 'update', ['a'], [], q))
  assert.equal(rows.kept, 5)
  rows.marked(slotOfText('a'), 3)
  assert.equal(rows.kept, 2)
  rows.start(new Map([[slotOfText('a'), 1n]]))
  assert.deepEqual([...rows.place()], [[slotOfText('a'), 3]])
  assert.deepEqual({ ...rows.run(rec(4, 'remove', ['a'], [])) }, { row: undefined, prev: 3 })
  rows.marked(slotOfText('a'), 4)
  assert.equal(rows.kept, 0)
})

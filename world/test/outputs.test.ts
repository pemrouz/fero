// world/outputs.ts, the `outputs` monitor of `text-key` (server/DESIGN.md 2.8, as built at S6, pick
// 19), on plain `data` sources in place of a server's backed ones: each of its checks red on its
// planted fault, and green on the same rows read the same way. The runner's seeds hold it over
// real backed sources, and the plants of `data-backing.3` and `.5` hold (a) and (c) there.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { $ } from 'data'
import { Outputs } from '../outputs.ts'
import type { Data } from '../../server/backing.ts'
import type { Fold } from '../log.ts'

const source = (rows: Record<string, unknown>): Data => $(rows) as unknown as Data

/** A fold whose rows end as `rows`; a row of `undefined` was removed. */
const foldOf = (rows: Record<string, unknown>): Fold => ({
  rows: new Map(Object.entries(rows).map(([k, v]) => [k, [{ seq: 1, value: 0 }, { seq: 2, value: v }]])),
}) as unknown as Fold

test('a capture at the open and after a told turn; another life\'s views are not captured', () => {
  const o = new Outputs()
  o.begin()
  o.open(0, 1, 'orders', source({ p0: 1, p1: 7 }))
  o.open(0, 1, 'totals', source({ srv0: 101 }))
  assert.equal(o.step(0, 1, new Set()), null)
  assert.equal(o.counts.captures, 2)
  assert.equal(o.step(0, 1, new Set(['orders'])), null)
  assert.equal(o.step(0, 1, new Set()), null)
  assert.equal(o.counts.captures, 3)
  assert.equal(o.step(0, 2, new Set(['orders'])), null, 'life 2 made no views')
  assert.equal(o.counts.captures, 3)
})

test('(a): a long-lived view that differs from the same view made fresh is red', () => {
  const o = new Outputs()
  o.begin()
  const real = source({ p0: 1, p1: 7 })
  const other = source({ p0: 1, p1: 8 })
  // A source whose fresh parent reads other rows, as a take never told would leave it.
  const stale = new Proxy(real, { get: (t, k) => (k === 'filter' ? (fn: () => boolean) => other.filter(fn) : Reflect.get(t, k)) })
  o.open(1, 3, 'orders', stale)
  assert.match(o.step(1, 3, new Set()) ?? '', /^monitor: outputs: server 1 life 3: orders's source is \{"p0":1,"p1":7\}, and built fresh \{"p0":1,"p1":8\}$/)
})

test('(b): the same rows give byte-equal outputs on every server, each other server counted once', () => {
  const o = new Outputs()
  o.begin()
  o.open(0, 1, 'orders', source({ p0: 1, p1: 7 }))
  assert.equal(o.step(0, 1, new Set()), null)
  o.open(2, 1, 'orders', source({ p0: 1, p1: 7 }))
  assert.equal(o.step(2, 1, new Set()), null)
  assert.equal(o.step(2, 1, new Set(['orders'])), null)
  assert.equal(o.counts.compared, 1)
  // The same rows met in another order: a plain source keeps the order they came in.
  o.open(1, 1, 'orders', source({ p1: 7, p0: 1 }))
  assert.match(o.step(1, 1, new Set()) ?? '', /^monitor: outputs: server 1 life 1: orders: the rows \[\["p0",1\],\["p1",7\]\] give outputs \{"p1":7,"p0":1\}/)
})

test('(c): each server\'s last capture, in its life now, holds the fold\'s rows', () => {
  const o = new Outputs()
  o.begin()
  o.open(0, 2, 'orders', source({ p0: 1, p1: 7 }))
  assert.equal(o.step(0, 2, new Set()), null)
  const folds = (rows: Record<string, unknown>): Map<string, Fold> => new Map([['orders', foldOf(rows)]])
  assert.equal(o.end(folds({ p0: 1, p1: 7, p2: undefined }), [2]), null)
  assert.match(o.end(folds({ p0: 1, p1: 8 }), [2]) ?? '', /server 0 life 2: its last capture of orders holds the rows \[\["p0",1\],\["p1",7\]\], and the fold of its log \[\["p0",1\],\["p1",8\]\]/)
  assert.match(o.end(folds({ p0: 1, p1: 7 }), [3]) ?? '', /server 0 life 3: no capture of orders/)
  assert.match(o.end(folds({ p0: 1, p1: 7 }), [2, 1]) ?? '', /server 1 life 1: no capture of orders/)
  o.begin()
  assert.match(o.end(folds({}), [2]) ?? '', /no capture/, 'a new seed keeps nothing')
})

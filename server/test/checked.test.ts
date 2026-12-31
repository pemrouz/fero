// A resource's check on a real server (spec/RULES.md): each kind of write a client in the same
// process makes, and the server's own, and a method's; what a writer is told; and that a refused
// one leaves the row as it was. One server a process, so this file is its own.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { FeroError, fero, op, type Opened, type Served } from '../index.ts'
import { endAll, ownDir, port } from './real.ts'

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-checked-'))
after(() => {
  endAll()
  fs.rmSync(scratch, { recursive: true, force: true })
})

type Row = { left: number, sold: number }

/** What a write ended with: `ok`, or its code, outcome and reason. */
const end = (p: PromiseLike<unknown>): Promise<string> => Promise.resolve(p).then(() => 'ok', (e: unknown) => {
  if (!(e instanceof FeroError)) throw e
  return `${e.code} ${e.outcome}: ${e.reason}`
})

test('every write passes the check, a client\'s, the server\'s own and a method\'s, on the row as it is', { timeout: 60_000 }, async () => {
  const check = (next: Row | undefined, now: Row | undefined): boolean | string => {
    if (next === undefined) return now?.left === 0 || `${now?.left} left`
    if (next.left === 13) throw new Error('unlucky')
    return next.left >= 0 || `only ${now?.left} left`
  }
  const methods = { sell: { at: 'row' as const, run: (n: number, ctx: any) => { ctx.at.left.set(op.incr(-n)); ctx.at.sold.set(op.incr(n)) } } }
  const hosts = [`127.0.0.1:${await port()}`]
  const here = { server: true as const, project: 'checked-test', hosts, me: 0, dir: ownDir(scratch) }
  const own = await fero('stock', { ...here, check }) as Served
  const shop = await fero('shop', { server: true, check, methods }) as Served
  const c = await fero('stock', { hosts }) as Opened, tea = c.at('tea') as any

  assert.equal(await end(own.set(['tea'], { left: 3, sold: 0 })), 'ok')
  assert.equal(await end(tea.left.set(op.incr(-5))), 'rule refused: only 3 left')
  assert.equal(await end(tea.left.set(13)), 'rule-threw refused: unlucky')
  assert.equal(await end(tea.remove()), 'rule refused: 3 left')
  assert.equal(await end(own.set(['tea', 'left'], -1)), 'rule refused: only 3 left')
  // Two items on one row are one change: the row between them is never seen.
  assert.equal(await end(c.batch([{ key: ['tea', 'left'], value: -1 }, { key: ['tea', 'left'], value: 2 }])), 'ok')
  assert.equal(await end(c.batch([{ key: ['tea', 'sold'], value: 9 }, { key: ['tea', 'left'], value: -1 }])), 'rule refused: only 2 left')
  // A batch refused names its item: one the leader refuses, and the first on the row the check refuses.
  const itemOf = (items: any[]): Promise<unknown> => Promise.resolve(c.batch(items)).then(() => 'ok', (e: unknown) => [(e as FeroError).code, (e as FeroError).key])
  const sold = { key: ['tea', 'sold'], value: 9 }
  assert.deepEqual(await itemOf([sold, { key: ['tea', 'left'], value: 1, if: { equals: 7 } }]), ['conflict', ['tea', 'left']])
  assert.deepEqual(await itemOf([sold, { key: ['tea', 'left'], value: -1 }]), ['rule', ['tea', 'sold']])
  assert.deepEqual(await tea.get({ fresh: true }), { left: 2, sold: 0 })
  // Many at once to one row: each on what the one before it left.
  const all = await Promise.all(Array.from({ length: 5 }, () => end(tea.left.set(op.incr(-1)))))
  assert.deepEqual(all, ['ok', 'ok', ...Array<string>(3).fill('rule refused: only 0 left')])
  assert.equal(await end(tea.remove()), 'ok')

  // A method's writes are one change too, and one refused takes the others with it.
  assert.equal(await end(shop.set(['tea'], { left: 3, sold: 0 })), 'ok')
  const at = (await fero('shop', { hosts }) as Opened).at('tea') as any
  assert.equal(await end(at.sell(1)), 'ok')
  assert.equal(await end(at.sell(5)), 'rule refused: only 2 left')
  assert.deepEqual(await at.get({ fresh: true }), { left: 2, sold: 1 })
})
